//! Three disposable voter processes, one TCP stream and one log per voter.
//! Run only on a trusted machine with synthetic balances.
use shanraq_core::{Currency::Usd, Money};
use shanraq_ledger::Transfer;
use shanraq_recovery::{
    Book, Command,
    consensus::{Coordinator, Fault, Reply, Request, Transport, Voter},
};
use shanraq_rtgs::{Priority, Status};
use std::{
    env,
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    process::{self, Child, Stdio},
    time::Duration,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const TIMEOUT: Duration = Duration::from_secs(10);
const fn usd(n: u64) -> Money {
    Money::from_minor(Usd, n)
}
const BOOK: Book<'static> = Book {
    id: "quorum-demo",
    opening: &[("A", usd(10000)), ("B", usd(5000))],
    limit: 16,
};

fn serve(dir: &Path, id: u8, restart: bool) -> Result<()> {
    let path = dir.join(format!("voter-{id}.log"));
    let mut voter = if restart {
        Voter::open(BOOK, id, &path)?
    } else {
        Voter::create(BOOK, id, &path)?
    };
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    println!("{}", listener.local_addr()?);
    io::stdout().flush()?;
    let mut peer = String::new();
    io::stdin().read_line(&mut peer)?;
    let (mut stream, addr) = listener.accept()?;
    if addr != peer.trim().parse::<SocketAddr>()? {
        return Err("unexpected coordinator".into());
    }
    drop(listener);
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let mut frame: Request = [0; std::mem::size_of::<Request>()];
    while stream.read(&mut frame[..1])? != 0 {
        stream.read_exact(&mut frame[1..])?;
        let Some(reply) = voter.handle(&frame)? else {
            break;
        };
        stream.write_all(&reply)?;
    }
    Ok(())
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Peer {
    _child: Process,
    socket: TcpStream,
}
impl Peer {
    fn start(dir: &Path, id: u8, restart: bool) -> Result<Self> {
        let mut child = Process(
            process::Command::new(env::current_exe()?)
                .arg(dir)
                .arg(id.to_string())
                .arg(restart.to_string())
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()?,
        );
        let mut addr = String::new();
        BufReader::new(child.0.stdout.take().unwrap()).read_line(&mut addr)?;
        let endpoint = addr.trim().parse::<SocketAddr>()?;
        if !endpoint.ip().is_loopback() {
            return Err("expected local voter".into());
        }
        let socket = TcpStream::connect_timeout(&endpoint, TIMEOUT)?;
        writeln!(child.0.stdin.take().unwrap(), "{}", socket.local_addr()?)?;
        socket.set_read_timeout(Some(TIMEOUT))?;
        socket.set_write_timeout(Some(TIMEOUT))?;
        Ok(Self {
            _child: child,
            socket,
        })
    }
}
struct Network([Option<Peer>; 3]);
impl Transport for Network {
    fn exchange(&mut self, id: u8, req: &Request) -> Option<Reply> {
        let peer = self.0[id as usize].as_mut()?;
        let mut reply: Reply = [0; std::mem::size_of::<Reply>()];
        peer.socket.write_all(req).ok()?;
        peer.socket.read_exact(&mut reply).ok()?;
        Some(reply)
    }
}
fn payment(id: &str, n: u64) -> Command<'static> {
    Command::Submit(
        Transfer {
            id: id.into(),
            from: "A".into(),
            to: "B".into(),
            amount: usd(n),
        },
        Priority::Normal,
    )
}
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let directory = args.next().ok_or("supply a fresh directory")?;
    let dir = Path::new(&directory);
    if let Some(id) = args.next() {
        return serve(
            dir,
            id.to_string_lossy().parse()?,
            args.next()
                .ok_or("missing mode")?
                .to_string_lossy()
                .parse()?,
        );
    }
    let mut net = Network([None, None, None]);
    for (id, peer) in net.0.iter_mut().enumerate() {
        *peer = Some(Peer::start(dir, id as u8, false)?)
    }
    let mut first = Coordinator::campaign(BOOK, 1, &mut net)?;
    first.submit(&mut net, payment("one", 2000))??;
    println!("Ballot 1: posted one payment on three voters.");
    net.0[0] = None;
    let mut second = Coordinator::campaign(BOOK, 2, &mut net)?;
    second.submit(&mut net, payment("one", 2000))??;
    assert_eq!(
        second.day().status("one"),
        Some(Status::Settled { sequence: 1 })
    );
    assert_eq!(second.day().journal().len(), 1);
    println!("Ballot 2: two voters recovered the original sequence, no duplicate debit.");
    net.0[1] = None;
    assert!(matches!(
        second.submit(&mut net, payment("two", 500)),
        Err(Fault::UnknownOutcome)
    ));
    assert!(matches!(
        Coordinator::campaign(BOOK, 3, &mut net),
        Err(Fault::NoQuorum)
    ));
    assert_eq!(second.day().journal().len(), 1);
    println!("Partition: one voter cannot confirm payment two.");
    for (id, peer) in net.0.iter_mut().enumerate().take(2) {
        *peer = Some(Peer::start(dir, id as u8, true)?)
    }
    let mut recovered = Coordinator::campaign(BOOK, 4, &mut net)?;
    recovered.submit(&mut net, payment("two", 500))??;
    recovered.submit(&mut net, Command::Close)??;
    let day = recovered.day();
    let report = day.reconcile(day.journal())?;
    assert!(report.closed);
    assert_eq!(report.settled, 2);
    assert_eq!(report.accounts["A"].closing, usd(7500));
    assert_eq!(report.accounts["B"].closing, usd(7500));
    println!("Ballot 4: two postings, A = USD 75.00, B = USD 75.00. Reconciled.");
    Ok(())
}
