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

struct Local([Voter; 3]);
impl Transport for Local {
    fn exchange(&mut self, id: u8, request: &Request) -> Option<Reply> {
        self.0.exchange(id, request)
    }
}

// A group has one barrier per active journal. Keep replies in voter order
// and join every writer before allowing another command on this book.
impl BatchTransport for Local {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        #[cfg(feature = "latency-profile")]
        let started = std::time::Instant::now();
        let [a, b, c] = &mut self.0;
        let send = |node: &mut Voter, i: usize| {
            node.handle_batch(frames[i].as_ref()?, payload)
                .ok()
                .flatten()
        };
        let replies = std::thread::scope(|scope| {
            let x = scope.spawn(|| send(a, 0));
            let y = scope.spawn(|| send(b, 1));
            let z = send(c, 2);
            [x.join().unwrap(), y.join().unwrap(), z]
        });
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
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.is_empty() {
        return Service::new(opening, limit, grants, 1024);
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
        };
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
    Ok(Replicated::new(leader, Local(links))?)
}
