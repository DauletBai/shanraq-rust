//! Child roles for the private, single-host automatic failover drill.
#[path = "automatic/cluster.rs"]
mod cluster;
use rustls::pki_types::PrivatePkcs8KeyDer;
use shanraq_core::{Currency::Usd, Money};
use shanraq_ledger::Transfer;
use shanraq_recovery::{
    Book, Command, Outcome,
    consensus::{
        Election, Voter,
        mtls::{Certificate, Endpoint, Identity, Network, ServeError},
    },
};
use shanraq_rtgs::{Priority, Status};
use std::{
    env, fs,
    io::{self, Write},
    net::{SocketAddr, TcpListener},
    path::Path,
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const TIMEOUT: Duration = Duration::from_secs(1);
const fn usd(n: u64) -> Money {
    Money::from_minor(Usd, n)
}
const BOOK: Book<'static> = Book {
    id: "private-drill",
    opening: &[("A", usd(10000)), ("B", usd(5000))],
    limit: 16,
};
fn cert(name: &str) -> io::Result<Certificate> {
    Ok(fs::read(format!("{name}.der"))?.into())
}
fn peers(role: &str) -> io::Result<[Certificate; 3]> {
    Ok([
        cert(&format!("{role}-0"))?,
        cert(&format!("{role}-1"))?,
        cert(&format!("{role}-2"))?,
    ])
}

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    let role = args.next().ok_or("missing role")?;
    let id: u8 = args.next().ok_or("missing id")?.parse()?;
    if id >= 3 || !matches!(role.as_str(), "voter" | "candidate") {
        return Err("invalid role or id".into());
    }
    let name = format!("{role}-{id}");
    let local = Identity {
        ca: cert("ca")?,
        leaf: cert(&name)?,
        key: PrivatePkcs8KeyDer::from(fs::read(format!("{name}.key"))?).into(),
    };
    if role == "voter" {
        let endpoint = Endpoint::new(local, peers("candidate")?, TIMEOUT)?;
        let filename = format!("{name}.journal");
        let path = Path::new(&filename);
        let action = args.next();
        let mode = args.next();
        let book = if mode.is_some() { cluster::BOOK } else { BOOK };
        let mut voter = match action.as_deref() {
            Some("new") => Voter::create(book, id, path)?,
            Some("restart") => Voter::open(book, id, path)?,
            _ => return Err("specify new or restart".into()),
        };
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        println!("{}", listener.local_addr()?);
        io::stdout().flush()?;
        for conn in listener.incoming() {
            let result = match mode.as_deref() {
                Some("reuse") => endpoint.serve_session(&mut voter, conn?),
                None | Some("fresh") => endpoint.serve_one(&mut voter, conn?),
                _ => return Err("unknown transport".into()),
            };
            match result {
                Err(ServeError::Storage(e)) => return Err(e.into()),
                Ok(()) | Err(ServeError::Peer(_) | ServeError::Refused) => {}
            }
        }
        return Ok(());
    }
    let mut address = || -> Result<SocketAddr> {
        let addr: SocketAddr = args.next().ok_or("missing voter")?.parse()?;
        if !addr.ip().is_loopback() {
            return Err("loopback only".into());
        }
        Ok(addr)
    };
    let mut net = Network::new(
        local,
        peers("voter")?,
        [address()?, address()?, address()?],
        TIMEOUT,
    )?;
    if let Some(mode) = args.next() {
        if id != 0 {
            return Err("benchmark needs candidate zero".into());
        }
        return cluster::run(
            net,
            &mode,
            args.next().ok_or("missing warmup")?.parse()?,
            args.next().ok_or("missing count")?.parse()?,
        );
    }
    let mut election = Election::new(BOOK, id, Duration::from_millis(650), Instant::now())?;
    let mut leading = false;
    loop {
        let active = election.tick(Instant::now(), &mut net)?;
        if active && !leading {
            // A replacement must recover the prior receipt before retrying.
            let before = election.day().unwrap().journal().len();
            let payment = |key: &str, amount| {
                Command::Submit(
                    Transfer {
                        id: key.into(),
                        from: "A".into(),
                        to: "B".into(),
                        amount: usd(amount),
                    },
                    Priority::Normal,
                )
            };
            let outcome = election.submit(&mut net, payment("one", 2000))??;
            assert!(matches!(
                outcome,
                Outcome::Payment(Status::Settled { sequence: 1 })
            ));
            if before > 0 {
                let second = election.submit(&mut net, payment("two", 500))??;
                assert!(matches!(
                    second,
                    Outcome::Payment(Status::Settled { sequence: 2 })
                ));
            }
            let day = election.day().unwrap();
            let report = day.reconcile(day.journal())?;
            let postings = if before == 0 { 1 } else { 2 };
            assert_eq!(day.journal().len(), postings);
            assert_eq!(
                report.accounts["A"].closing,
                usd(if before == 0 { 8000 } else { 7500 })
            );
            assert_eq!(
                report.accounts["B"].closing,
                usd(if before == 0 { 7000 } else { 7500 })
            );
            println!(
                "leader {} recovered {before} postings {postings}",
                election.ballot().unwrap()
            );
        } else if !active && leading {
            assert!(election.day().is_none());
            println!("demoted");
        } else if !active && !leading {
            println!("waiting");
        }
        io::stdout().flush()?;
        leading = active;
        thread::sleep(Duration::from_millis(100));
    }
}
