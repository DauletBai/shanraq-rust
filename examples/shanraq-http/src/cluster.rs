//! Opt-in private-network roles. The client-facing API stays on loopback.
use shanraq_engine::Replicated;
use shanraq_recovery::{
    Book,
    consensus::{
        BatchTransport, Coordinator, Frames, Replies, Reply, Request, Transport, Voter,
        mtls::{Certificate, Endpoint, Identity, Network, Quorum, ServeError},
    },
};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    net::{SocketAddr, TcpListener},
    path::Path,
    time::Duration,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const TIMEOUT: Duration = Duration::from_secs(1);

fn address(raw: &OsStr, bind: bool) -> Result<SocketAddr> {
    let addr: SocketAddr = raw.to_str().ok_or("invalid address")?.parse()?;
    let SocketAddr::V4(v4) = addr else {
        return Err("expected IPv4".into());
    };
    if !(v4.ip().is_loopback() || v4.ip().is_private())
        || (v4.port() == 0 && !(bind && v4.ip().is_loopback()))
    {
        return Err("expected an explicit private or loopback address and port".into());
    }
    Ok(addr)
}

fn cert(name: &str) -> Result<Certificate> {
    Ok(fs::read(format!("{name}.der"))?.into())
}

fn peers(role: &str) -> Result<[Certificate; 3]> {
    Ok([
        cert(&format!("{role}-0"))?,
        cert(&format!("{role}-1"))?,
        cert(&format!("{role}-2"))?,
    ])
}

fn identity(name: &str) -> Result<Identity> {
    Ok(Identity {
        ca: cert("ca")?,
        leaf: cert(name)?,
        key: fs::read(format!("{name}.key"))?.try_into()?,
    })
}

pub fn serve() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(2).collect();
    let [index, endpoint, mode, day] = args.as_slice() else {
        return Err("expected --voter ID IP:PORT new|open BOOK".into());
    };
    let id: u8 = index.to_str().ok_or("invalid voter")?.parse()?;
    if id >= 3 {
        return Err("invalid voter".into());
    }
    let book = Book {
        id: day.to_str().ok_or("invalid book")?,
        opening: &crate::api::opening(),
        limit: crate::api::MAX_POSTINGS,
    };
    let name = format!("voter-{id}");
    let server = Endpoint::new(identity(&name)?, peers("candidate")?, TIMEOUT)?;
    let listener = TcpListener::bind(address(endpoint, true)?)?;
    let file = format!("{name}.journal");
    let path = Path::new(&file);
    let mut node = match mode.to_str() {
        Some("new") => Voter::create(book, id, path)?,
        Some("open") => Voter::open(book, id, path)?,
        _ => return Err("expected new or open".into()),
    };
    println!("{}", listener.local_addr()?);
    for socket in listener.incoming() {
        match server.serve_session(&mut node, socket?) {
            Err(ServeError::Storage(e)) => return Err(e.into()),
            Ok(()) | Err(ServeError::Peer(_) | ServeError::Refused) => {}
        }
    }
    Ok(())
}

// A degraded run must never enter a benchmark as a healthy three-voter run.
// A missing reply can mask a durable vote. Return no quorum and stop the writer.
pub struct Links {
    inner: Quorum,
    require_all: bool,
}
impl Links {
    fn check(&self, replies: Replies) -> Replies {
        if self.require_all
            && replies
                .iter()
                .enumerate()
                .any(|(i, r)| r.is_none() && self.inner.pending_write() != Some(i))
        {
            [None; 3]
        } else {
            replies
        }
    }
}
impl Transport for Links {
    fn pending_write(&self) -> Option<usize> {
        self.inner.pending_write()
    }
    fn exchange(&mut self, id: u8, r: &Request) -> Option<Reply> {
        self.inner.exchange(id, r)
    }
    fn broadcast(&mut self, frames: Frames) -> Replies {
        let replies = self.inner.broadcast(frames);
        self.check(replies)
    }
}
impl BatchTransport for Links {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        let replies = self.inner.broadcast_batch(frames, payload);
        self.check(replies)
    }
}
pub fn connect(
    book: Book<'_>,
    epoch: &OsStr,
    args: &[OsString],
    require_all: bool,
    quorum: bool,
) -> Result<Replicated<Links>> {
    let [a, b, c] = args else {
        return Err("expected --cluster BOOK BALLOT VOTER0 VOTER1 VOTER2".into());
    };
    let ballot: u64 = epoch.to_str().ok_or("invalid ballot")?.parse()?;
    if ballot == 0 || !ballot.is_multiple_of(4) {
        return Err("candidate 0 requires a fresh positive multiple of four".into());
    }
    let endpoints = [address(a, false)?, address(b, false)?, address(c, false)?];
    if endpoints[0] == endpoints[1] || endpoints[0] == endpoints[2] || endpoints[1] == endpoints[2]
    {
        return Err("duplicate voter endpoint".into());
    }
    let inner = Network::new(
        identity("candidate-0")?,
        peers("voter")?,
        endpoints,
        TIMEOUT,
    )?
    .with_reuse()
    .into_parallel()?;
    let mut links = Links {
        inner: Quorum::new(inner),
        require_all,
    };
    let leader = Coordinator::campaign(book, ballot, &mut links)?;
    if quorum {
        links.inner.enable_writes();
    }
    Ok(Replicated::new(leader, links)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_private_explicit_endpoints() {
        for bad in [
            "0.0.0.0:80",
            "192.0.2.7:443",
            "10.0.0.1:0",
            "[::]:8000",
            "localhost:44",
        ] {
            assert!(address(OsStr::new(bad), true).is_err());
        }
        assert!(address(OsStr::new("127.0.0.1:0"), false).is_err());
        assert!(address(OsStr::new("127.0.0.1:0"), true).is_ok());
        assert!(address(OsStr::new("10.0.0.1:4700"), false).is_ok());
    }
}
