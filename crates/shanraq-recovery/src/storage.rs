use super::*;
use command::SIZE;
use std::fs::OpenOptions;
use std::io::{Read, Seek, Write};

const HASH: u64 = 32;

/// Keep the witness path stable across all writers and failovers.
#[derive(Clone, Copy)]
pub struct Files<'a> {
    pub witness: &'a Path,
    pub primary: &'a Path,
    pub standby: &'a Path,
}

// Release the lock when its owner finishes, even if a concurrent process
// launch temporarily inherited a duplicate of the underlying descriptor.
pub(super) struct LockedFile(File);

impl std::ops::Deref for LockedFile {
    type Target = File;

    fn deref(&self) -> &File {
        &self.0
    }
}

impl std::ops::DerefMut for LockedFile {
    fn deref_mut(&mut self) -> &mut File {
        &mut self.0
    }
}

impl Drop for LockedFile {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub(super) fn writer(path: &Path, create: bool) -> Result<LockedFile, Error> {
    let mut opts = OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.read(true).append(true).create_new(create).open(path)?;
    file.try_lock().map_err(io::Error::from)?;
    let file = LockedFile(file);
    if !file.metadata()?.is_file() {
        return Err(Error::InvalidData);
    }
    Ok(file)
}

pub(super) fn reader(path: &Path) -> Result<LockedFile, Error> {
    let file = File::open(path)?;
    file.try_lock_shared().map_err(io::Error::from)?;
    let file = LockedFile(file);
    if !file.metadata()?.is_file() {
        return Err(Error::InvalidData);
    }
    Ok(file)
}

pub(super) fn sync(file: &File, _path: &Path) -> io::Result<()> {
    file.sync_all()?;
    #[cfg(unix)]
    {
        let parent = _path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        File::open(parent)?.sync_all()?;
    }
    Ok(())
}

fn length(count: u64) -> Result<u64, Error> {
    count
        .checked_mul(SIZE as u64)
        .and_then(|n| n.checked_add(HASH))
        .ok_or(Error::InvalidData)
}

fn check(file: &mut File, bytes: &[u8]) -> Result<(), Error> {
    let mut buf = [0; SIZE];
    file.read_exact(&mut buf[..bytes.len()])?;
    if &buf[..bytes.len()] != bytes {
        return Err(Error::InvalidData);
    }
    Ok(())
}

// A witness contains exactly one digest for the opening and one per commit.
// Check a trusted prefix even when a writer died after sync but before reply.
fn committed(witness: &mut File, anchor: Checkpoint) -> Result<u64, Error> {
    let bytes = witness.metadata()?.len();
    if bytes < HASH || bytes % HASH != 0 {
        return Err(Error::InvalidData);
    }
    let count = bytes / HASH - 1;
    if anchor.commands > count {
        return Err(Error::CheckpointMismatch);
    }
    witness.seek(io::SeekFrom::Start(anchor.commands * HASH))?;
    let mut observed = [0; 32];
    witness.read_exact(&mut observed)?;
    if observed != anchor.digest {
        return Err(Error::CheckpointMismatch);
    }
    witness.rewind()?;
    Ok(count)
}

// Replay a bounded prefix. Reject retries encoded as events, noncanonical
// padding, invalid transitions and any divergence in the committed history.
fn replay(
    book: Book<'_>,
    src: &mut File,
    count: u64,
    mut visit: impl FnMut(&[u8], Checkpoint) -> Result<(), Error>,
) -> Result<(Day, Checkpoint), Error> {
    let (mut day, mut head) = book.initial()?;
    if count > (book.limit as u64).saturating_mul(2).saturating_add(1) {
        return Err(Error::InvalidData);
    }
    src.rewind()?;
    check(src, &head.digest)?;
    visit(&head.digest, head)?;
    let mut record = [0; SIZE];
    for _ in 0..count {
        src.read_exact(&mut record)?;
        head = head.next(&record);
        visit(&record, head)?;
        let (_, canonical) = Command::decode(&record)?
            .apply(&mut day)
            .map_err(|_| Error::InvalidData)?;
        if canonical != Some(record) {
            return Err(Error::InvalidData);
        }
    }
    day.reconcile(day.journal())?;
    Ok((day, head))
}

// Verify the bytes read back from a new copy, independently of its source.
fn verify(file: &mut File, expected: Checkpoint) -> Result<(), Error> {
    if file.metadata()?.len() != length(expected.commands)? {
        return Err(Error::InvalidData);
    }
    file.rewind()?;
    let mut head = Checkpoint {
        commands: 0,
        digest: [0; 32],
    };
    file.read_exact(&mut head.digest)?;
    let mut record = [0; SIZE];
    for _ in 0..expected.commands {
        file.read_exact(&mut record)?;
        head = head.next(&record);
    }
    if head != expected {
        return Err(Error::CheckpointMismatch);
    }
    Ok(())
}

impl Book<'_> {
    /// Create three exclusive files. A failed setup may leave files for inspection.
    pub fn create(self, files: Files<'_>) -> Result<MirroredDay, Error> {
        let (day, head) = self.initial()?;
        let mut witness = writer(files.witness, true)?;
        let mut primary = writer(files.primary, true)?;
        let mut standby = writer(files.standby, true)?;
        primary.write_all(&head.digest)?;
        standby.write_all(&head.digest)?;
        sync(&primary, files.primary)?;
        sync(&standby, files.standby)?;
        witness.write_all(&head.digest)?;
        sync(&witness, files.witness)?;
        Ok(MirroredDay {
            day,
            head,
            primary,
            standby,
            witness,
            disabled: false,
        })
    }

    /// Ordinary restart requires identical, complete files. Supply the latest
    /// independently retained prefix. A torn or extra tail requires intervention.
    pub fn open(self, files: Files<'_>, anchor: Checkpoint) -> Result<MirroredDay, Error> {
        let mut witness = writer(files.witness, false)?;
        let count = committed(&mut witness, anchor)?;
        let mut primary = writer(files.primary, false)?;
        let mut standby = writer(files.standby, false)?;
        let size = length(count)?;
        if primary.metadata()?.len() != size || standby.metadata()?.len() != size {
            return Err(Error::InvalidData);
        }
        let (day, head) = replay(self, &mut primary, count, |bytes, step| {
            check(&mut witness, &step.digest)?;
            check(&mut standby, bytes)
        })?;
        primary.sync_all()?;
        standby.sync_all()?;
        witness.sync_all()?;
        Ok(MirroredDay {
            day,
            head,
            primary,
            standby,
            witness,
            disabled: false,
        })
    }

    /// Rebuild two new files from a survivor under the ORIGINAL witness lock.
    /// Up to one speculative group beyond the commit point is not copied.
    /// Preserve the survivor and both old files for incident review.
    pub fn failover(
        self,
        files: Files<'_>,
        survivor: &Path,
        anchor: Checkpoint,
    ) -> Result<MirroredDay, Error> {
        let mut witness = writer(files.witness, false)?;
        let count = committed(&mut witness, anchor)?;
        let mut src = reader(survivor)?;
        let size = length(count)?;
        if !(size..=size.saturating_add((SIZE * MAX_GROUP) as u64)).contains(&src.metadata()?.len())
        {
            return Err(Error::InvalidData);
        }
        let (day, head) = replay(self, &mut src, count, |_, step| {
            check(&mut witness, &step.digest)
        })?;
        witness.sync_all()?;
        let primary = copy_prefix(&mut src, files.primary, head)?;
        let standby = copy_prefix(&mut src, files.standby, head)?;
        Ok(MirroredDay {
            day,
            head,
            primary,
            standby,
            witness,
            disabled: false,
        })
    }

    /// Offline drill after loss of the witness. The operator MUST fence all old
    /// writers first and supply the exact, independently trusted latest checkpoint.
    pub fn restore_offline(
        self,
        files: Files<'_>,
        backup: &Path,
        latest: Checkpoint,
    ) -> Result<MirroredDay, Error> {
        let mut src = reader(backup)?;
        // Reject a wrong book before creating any destination files.
        check(&mut src, &self.initial()?.1.digest)?;
        verify(&mut src, latest)?;
        let mut witness = writer(files.witness, true)?;
        let primary = copy_prefix(&mut src, files.primary, latest)?;
        let standby = copy_prefix(&mut src, files.standby, latest)?;
        let (day, head) = replay(self, &mut src, latest.commands, |_, step| {
            witness.write_all(&step.digest)?;
            Ok(())
        })?;
        if head != latest {
            return Err(Error::CheckpointMismatch);
        }
        sync(&witness, files.witness)?;
        Ok(MirroredDay {
            day,
            head,
            primary,
            standby,
            witness,
            disabled: false,
        })
    }
}

fn copy_prefix(src: &mut File, path: &Path, head: Checkpoint) -> Result<LockedFile, Error> {
    let mut dst = writer(path, true)?;
    src.rewind()?;
    let size = length(head.commands)?;
    if io::copy(&mut src.take(size), &mut *dst)? != size {
        return Err(Error::InvalidData);
    }
    sync(&dst, path)?;
    verify(&mut dst, head)?;
    Ok(dst)
}

impl MirroredDay {
    /// Pause submissions, create an exclusive backup and read it back.
    /// The caller must retain the returned checkpoint separately.
    pub fn backup(&mut self, path: &Path) -> Result<Checkpoint, Error> {
        let head = self.checkpoint()?;
        copy_prefix(&mut self.primary, path, head)?;
        Ok(head)
    }

    pub(super) fn publish(
        &mut self,
        records: &[u8],
        digests: &[u8],
        next: Checkpoint,
    ) -> Result<(), Error> {
        self.commit(records, digests).map_err(Error::Uncertain)?;
        self.head = next;
        Ok(())
    }

    fn commit(&mut self, records: &[u8], digests: &[u8]) -> io::Result<()> {
        self.primary.write_all(records)?;
        self.standby.write_all(records)?;
        #[cfg(test)]
        crash_at("before-primary");
        self.primary.sync_all()?;
        #[cfg(test)]
        crash_at("after-primary");
        self.standby.sync_all()?;
        #[cfg(test)]
        crash_at("after-standby");
        self.witness.write_all(digests)?;
        #[cfg(test)]
        crash_at("before-witness-sync");
        self.witness.sync_all()?;
        #[cfg(test)]
        crash_at("after-witness-sync");
        Ok(())
    }
}

#[cfg(test)]
fn crash_at(point: &str) {
    if std::env::var("SHANRAQ_GROUP_TEST_EXIT").as_deref() == Ok(point) {
        std::process::exit(19);
    }
}
