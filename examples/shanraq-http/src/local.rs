//! Single process, three locked voter journals. No network or site isolation.
use shanraq_engine::{Grouped, Replicated};
use shanraq_money::Money;
use shanraq_recovery::{
    Book,
    consensus::{
        BatchTransport, Coordinator, Frames, Replies, Reply, Request, Snapshot, Transport, Voter,
    },
};
use shanraq_security::{Error, Grant, Service};
use std::{env, fs, io, path::Path};

use std::{
    sync::{
        Arc,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread::{Builder, JoinHandle},
};

// One owner per locked journal. There is at most one unanswered command
// per lane: only Local can dispatch, and it drains both lanes before returning.
struct Command {
    header: Request,
    batch: Option<Arc<[u8]>>,
}

struct Lane {
    jobs: Option<SyncSender<Command>>,
    replies: Receiver<Option<Reply>>,
    worker: Option<JoinHandle<()>>,
}

impl Lane {
    fn start(id: usize, mut voter: Voter) -> io::Result<Self> {
        let (jobs, requests) = sync_channel::<Command>(1);
        let (responses, replies) = sync_channel(1);
        let worker = Builder::new()
            .name(format!("local-journal-{id}"))
            .spawn(move || {
                while let Ok(job) = requests.recv() {
                    let result = match job.batch {
                        Some(payload) => voter.handle_batch(&job.header, &payload),
                        None => voter.handle(&job.header),
                    };
                    if responses.send(result.ok().flatten()).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            jobs: Some(jobs),
            replies,
            worker: Some(worker),
        })
    }

    fn send(&self, header: Request, batch: Option<Arc<[u8]>>) -> bool {
        self.jobs
            .as_ref()
            .is_some_and(|tx| tx.send(Command { header, batch }).is_ok())
    }

    fn finish(&self, sent: bool) -> Option<Reply> {
        if !sent {
            return None;
        }
        self.replies.recv().ok().flatten()
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Local {
    lanes: [Lane; 2],
    inline: Voter,
}

impl Local {
    fn new([a, b, inline]: [Voter; 3]) -> io::Result<Self> {
        Ok(Self {
            lanes: [Lane::start(0, a)?, Lane::start(1, b)?],
            inline,
        })
    }

    // Single submissions and grouped writes share the same bounded lanes.
    // Always drain both replies before reusing either lane.
    fn dispatch(&mut self, frames: Frames, payload: Option<Arc<[u8]>>) -> Replies {
        #[cfg(feature = "latency-profile")]
        let payload_is_batch = payload.is_some();
        let [a, b, c] = frames;
        let [x, y] = &self.lanes;
        let sent_x = a.is_some_and(|h| x.send(h, payload.clone()));
        let sent_y = b.is_some_and(|h| y.send(h, payload.clone()));
        let z = c.and_then(|h| {
            match payload {
                Some(bytes) => self.inline.handle_batch(&h, &bytes),
                None => self.inline.handle(&h),
            }
            .ok()
            .flatten()
        });
        #[cfg(feature = "latency-profile")]
        let waiting = payload_is_batch.then(std::time::Instant::now);
        let replies = [x.finish(sent_x), y.finish(sent_y), z];
        #[cfg(feature = "latency-profile")]
        if let Some(start) = waiting {
            crate::latency::DRAIN.elapsed(start);
        }
        replies
    }
}

impl Transport for Local {
    fn broadcast(&mut self, frames: Frames) -> Replies {
        self.dispatch(frames, None)
    }

    fn exchange(&mut self, id: u8, request: &Request) -> Option<Reply> {
        if id == 2 {
            return self.inline.handle(request).ok().flatten();
        }
        let lane = self.lanes.get(id as usize)?;
        lane.finish(lane.send(*request, None))
    }
}

impl BatchTransport for Local {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        #[cfg(feature = "latency-profile")]
        let started = std::time::Instant::now();
        let replies = self.dispatch(frames, Some(Arc::from(payload)));
        #[cfg(feature = "latency-profile")]
        crate::latency::VOTERS.elapsed(started);
        replies
    }
}

enum Start<'a> {
    Create,
    Local,
    Full,
    Image(&'a Path, Snapshot),
}

// No network listener. The caller retains the returned anchor separately.
pub fn export() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(2).collect();
    let [dir, id, file] = args.as_slice() else {
        return Err(io::Error::other("expected --snapshot DIR BOOK NEW_FILE"));
    };
    let id = id
        .to_str()
        .ok_or_else(|| io::Error::other("invalid book"))?;
    shanraq_core::Id::new(id).map_err(|_| io::Error::other("invalid book"))?;
    let book = Book {
        id,
        opening: &crate::api::opening(),
        limit: crate::api::MAX_POSTINGS,
    };
    let mut engine =
        start(Path::new(dir), book, Start::Local).map_err(|e| io::Error::other(e.to_string()))?;
    let anchor = engine.save(Path::new(file)).map_err(io::Error::other)?;
    print!("{} ", anchor.slots);
    for byte in anchor.digest {
        print!("{byte:02x}");
    }
    println!();
    Ok(())
}

fn anchor(slots: &std::ffi::OsStr, hash: &std::ffi::OsStr) -> Option<Snapshot> {
    let slots = slots.to_str()?.parse().ok()?;
    let hex = hash.to_str()?;
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut digest = [0; 32];
    for (i, b) in digest.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(Snapshot { slots, digest })
}

pub fn service(
    opening: &[(&str, Money)],
    limit: usize,
    grants: Vec<Grant>,
) -> Result<Service, Error> {
    configured(opening, limit, grants).map(|(service, _)| service)
}

pub(crate) fn configured(
    opening: &[(&str, Money)],
    limit: usize,
    grants: Vec<Grant>,
) -> Result<(Service, bool), Error> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.is_empty() {
        return Service::new(opening, limit, grants, 1024).map(|s| (s, false));
    }
    let serial = args.first().is_some_and(|arg| arg == "--serial");
    let [mode, path, book_id, extra @ ..] = &args[usize::from(serial)..] else {
        return Err(Error::Configuration);
    };
    #[cfg(feature = "cluster")]
    if let Some(
        flag @ ("--cluster" | "--cluster-check" | "--cluster-quorum" | "--cluster-quorum-check"),
    ) = mode.to_str()
    {
        let id = path.to_str().ok_or(Error::Configuration)?;
        let book = Book { id, opening, limit };
        let connect = || {
            crate::cluster::connect(
                book,
                book_id,
                extra,
                flag.ends_with("-check"),
                flag.starts_with("--cluster-quorum"),
            )
            .map_err(|e| {
                eprintln!("Settlement cluster: {e}");
                Error::Unavailable
            })
        };
        return if serial {
            Service::with_backend(opening, grants, 1024, connect)
        } else {
            Service::with_backend(opening, grants, 1024, || connect().map(Grouped))
        }
        .map(|s| (s, false));
    }
    let strategy = match (mode.to_str(), extra) {
        (Some("--create"), []) => Start::Create,
        (Some("--open"), []) => Start::Local,
        (Some("--full-replay"), []) => Start::Full,
        (Some("--restore"), [file, slots, hash]) => Start::Image(
            Path::new(file),
            anchor(slots, hash).ok_or(Error::Configuration)?,
        ),
        _ => return Err(Error::Configuration),
    };
    let id = book_id.to_str().ok_or(Error::Configuration)?;
    shanraq_core::Id::new(id).map_err(|_| Error::Configuration)?;
    let book = Book { id, opening, limit };
    let open = || {
        start(Path::new(path), book, strategy).map_err(|e| {
            eprintln!("Settlement storage: {e}");
            Error::Unavailable
        })
    };
    if serial {
        Service::with_backend(opening, grants, 1024, open)
    } else {
        Service::with_backend(opening, grants, 1024, || open().map(Grouped))
    }
    .map(|s| (s, !serial))
}

fn start(
    path: &Path,
    book: Book<'_>,
    strategy: Start<'_>,
) -> Result<Replicated<Local>, Box<dyn std::error::Error>> {
    let create = matches!(strategy, Start::Create);
    if create {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(path)?;
        #[cfg(unix)]
        fs::File::open(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?
        .sync_all()?;
    }
    let mut nodes = Vec::new();
    for id in 0..3 {
        let journal = path.join(format!("voter-{id}.journal"));
        nodes.push(if create {
            Voter::create(book, id, &journal)?
        } else {
            Voter::open(book, id, &journal)?
        });
    }
    // All three exclusive locks remain held through this manual campaign.
    let ballot = nodes
        .iter()
        .map(Voter::promised_ballot)
        .max()
        .unwrap()
        .checked_add(1)
        .ok_or_else(|| io::Error::other("ballot exhausted"))?;
    let mut links: [Voter; 3] = nodes
        .try_into()
        .map_err(|_| io::Error::other("missing voter"))?;
    let leader = match strategy {
        Start::Local => Coordinator::campaign_local(book, ballot, &mut links)?,
        Start::Image(file, anchor) => {
            Coordinator::campaign_from_snapshot(book, ballot, &mut links, file, anchor)?
        }
        Start::Full | Start::Create => Coordinator::campaign(book, ballot, &mut links)?,
    };
    Ok(Replicated::new(leader, Local::new(links)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_and_disconnected_lanes_release_all_locks() {
        let dir = env::temp_dir().join(format!("journal-lanes-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let book = Book {
            id: "lanes",
            opening: &crate::api::opening(),
            limit: crate::api::MAX_POSTINGS,
        };
        {
            let voters = std::array::from_fn(|i| {
                Voter::create(book, i as u8, &dir.join(format!("voter-{i}.journal"))).unwrap()
            });
            let mut net = Local::new(voters).unwrap();
            let req: Request = std::array::from_fn(|_| 0);
            assert!(net.exchange(3, &req).is_none());
            assert_eq!(net.broadcast_batch([None; 3], &[]), [None; 3]);
            net.lanes[0].jobs.take();
            assert!(net.exchange(0, &req).is_none());
            assert_eq!(net.broadcast_batch([Some(req), None, None], &[]), [None; 3]);
        }
        drop(start(&dir, book, Start::Full).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }
}
