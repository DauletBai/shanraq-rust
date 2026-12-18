//! TLS 1.3 with a private CA, fixed peer certificates and bounded optional connection reuse.
use super::*;
mod parallel;
pub use parallel::{Parallel, Quorum};
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, Stream,
    pki_types::{CertificateDer, PrivateKeyDer, ServerName},
    server::WebPkiClientVerifier,
    version::TLS13,
};
use std::{
    net::{SocketAddr, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};

#[expect(
    deprecated,
    reason = "Use the workspace ring backend for this classical TLS 1.3 drill"
)]
fn default_provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

const PROTOCOL: &[u8] = b"shanraq-rtgs/1";
pub type Certificate = CertificateDer<'static>;
type Setup<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Use a dedicated CA and distinct leaf certificates for each role and ID.
pub struct Identity {
    pub ca: Certificate,
    pub leaf: Certificate,
    pub key: PrivateKeyDer<'static>,
}

fn roots(ca: Certificate, peers: &[Certificate; 3]) -> Setup<RootCertStore> {
    if peers[0] == peers[1] || peers[0] == peers[2] || peers[1] == peers[2] {
        return Err("duplicate peer certificate".into());
    }
    let mut trust = RootCertStore::empty();
    trust.add(ca)?;
    Ok(trust)
}

// Bound the entire handshake and frame, even on partial reads.
struct Socket(TcpStream, Instant);

const SESSION_FRAMES: usize = 256;
struct Channel {
    tls: ClientConnection,
    socket: Socket,
    remaining: usize,
    message: Vec<u8>,
}
impl Socket {
    fn remaining(&self) -> io::Result<Duration> {
        self.1
            .checked_duration_since(Instant::now())
            .filter(|t| !t.is_zero())
            .ok_or(io::ErrorKind::TimedOut.into())
    }
}
impl Read for Socket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.set_read_timeout(Some(self.remaining()?))?;
        self.0.read(buf)
    }
}
impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.set_write_timeout(Some(self.remaining()?))?;
        self.0.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}
fn deadline(timeout: Duration) -> io::Result<Instant> {
    Instant::now()
        .checked_add(timeout)
        .filter(|_| !timeout.is_zero())
        .ok_or(io::ErrorKind::InvalidInput.into())
}

/// The address locates a voter. Its DNS name and pinned leaf identify it.
pub struct Network {
    config: Arc<ClientConfig>,
    channels: [Option<Channel>; 3],
    reuse: bool,
    addresses: [SocketAddr; 3],
    voters: [Certificate; 3],
    timeout: Duration,
}

impl Network {
    pub fn new(
        local: Identity,
        voters: [Certificate; 3],
        addresses: [SocketAddr; 3],
        timeout: Duration,
    ) -> Setup<Self> {
        deadline(timeout)?;
        let mut config = ClientConfig::builder_with_provider(default_provider().into())
            .with_protocol_versions(&[&TLS13])?
            .with_root_certificates(roots(local.ca, &voters)?)
            .with_client_auth_cert(vec![local.leaf], local.key)?;
        config.alpn_protocols = vec![PROTOCOL.to_vec()];
        config.resumption = rustls::client::Resumption::disabled();
        Ok(Self {
            config: config.into(),
            channels: std::array::from_fn(|_| None),
            reuse: false,
            addresses,
            voters,
            timeout,
        })
    }

    /// Pair with Endpoint::serve_session on dedicated single-writer links.
    pub fn with_reuse(mut self) -> Self {
        self.reuse = true;
        self
    }

    fn connect(&self, id: usize, end: Instant) -> Setup<Channel> {
        let stream = TcpStream::connect_timeout(&self.addresses[id], self.timeout)?;
        let mut socket = Socket(stream, end);
        let name = ServerName::try_from(format!("voter-{id}.shanraq.test"))?;
        let mut tls = ClientConnection::new(self.config.clone(), name)?;
        while tls.is_handshaking() {
            tls.complete_io(&mut socket)?;
        }
        if tls.alpn_protocol() != Some(PROTOCOL)
            || tls.peer_certificates().and_then(|c| c.first()) != Some(&self.voters[id])
        {
            return Err("wrong voter identity or protocol".into());
        }
        Ok(Channel {
            tls,
            socket,
            remaining: SESSION_FRAMES,
            message: Vec::new(),
        })
    }

    fn call(&mut self, id: usize, request: &Request, payload: &[u8]) -> Setup<Reply> {
        if id >= 3
            || request[1] as usize != id
            || (if request[0] == BATCH {
                payload_len(request) != Some(payload.len())
            } else {
                !payload.is_empty()
            })
        {
            return Err("invalid request envelope".into());
        }
        let end = deadline(self.timeout)?;
        // Take before I/O. A broken stream or an ambiguous write is never retried.
        let mut channel = match self.channels[id].take() {
            // Discard an idle session before sending a new request. Never
            // resend after I/O, even when a reply was lost.
            Some(existing) if existing.socket.1 > Instant::now() => existing,
            _ => self.connect(id, end)?,
        };
        channel.socket.1 = end;
        let mut stream = Stream::new(&mut channel.tls, &mut channel.socket);
        if payload.is_empty() {
            stream.write_all(request)?;
        } else {
            // Write a contiguous TLS message so the header cannot stall the body.
            let message = &mut channel.message;
            message.clear();
            message.reserve_exact(request.len() + payload.len());
            message.extend_from_slice(request);
            message.extend_from_slice(payload);
            stream.write_all(message)?;
        }
        stream.flush()?;
        let mut reply: Reply = [0; 40 + command::SIZE];
        stream.read_exact(&mut reply)?;
        channel.remaining -= 1;
        if self.reuse && channel.remaining > 0 && verify(request, &reply).is_some() {
            self.channels[id] = Some(channel);
        }
        Ok(reply)
    }
}
impl Transport for Network {
    fn exchange(&mut self, id: u8, request: &Request) -> Option<Reply> {
        if id >= 3 || request[1] != id {
            return None;
        }
        self.call(id as usize, request, &[]).ok()
    }
}

impl BatchTransport for Network {
    fn broadcast_batch(&mut self, frames: Frames, payload: &[u8]) -> Replies {
        std::array::from_fn(|id| self.call(id, frames[id].as_ref()?, payload).ok())
    }
}

/// A voter accepts proposals only from the pinned owner of the ballot.
pub struct Endpoint {
    config: Arc<ServerConfig>,
    candidates: [Certificate; 3],
    timeout: Duration,
}
impl Endpoint {
    pub fn new(local: Identity, candidates: [Certificate; 3], timeout: Duration) -> Setup<Self> {
        deadline(timeout)?;
        let provider = Arc::new(default_provider());
        let verifier = WebPkiClientVerifier::builder_with_provider(
            roots(local.ca, &candidates)?.into(),
            provider.clone(),
        )
        .build()?;
        let mut config = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&TLS13])?
            .with_client_cert_verifier(verifier)
            .with_single_cert(vec![local.leaf], local.key)?;
        config.alpn_protocols = vec![PROTOCOL.to_vec()];
        config.send_tls13_tickets = 0;
        Ok(Self {
            config: config.into(),
            candidates,
            timeout,
        })
    }

    /// Peer failures affect this connection only. Stop the voter on storage errors.
    pub fn serve_one(&self, voter: &mut Voter, stream: TcpStream) -> Result<(), ServeError> {
        self.serve(voter, stream, 1)
    }

    /// Dedicated connection only. A serial listener cannot process competing
    /// candidates until this returns. Use serve_one for the failover drill.
    pub fn serve_session(&self, voter: &mut Voter, stream: TcpStream) -> Result<(), ServeError> {
        self.serve(voter, stream, SESSION_FRAMES)
    }

    fn serve(&self, voter: &mut Voter, stream: TcpStream, frames: usize) -> Result<(), ServeError> {
        let mut socket = Socket(stream, deadline(self.timeout)?);
        let mut tls = ServerConnection::new(self.config.clone()).map_err(io::Error::other)?;
        while tls.is_handshaking() {
            tls.complete_io(&mut socket)?;
        }
        let id = self
            .candidates
            .iter()
            .position(|c| tls.peer_certificates().and_then(|chain| chain.first()) == Some(c));
        let Some(id) = id else {
            return Err(ServeError::Refused);
        };
        if tls.alpn_protocol() != Some(PROTOCOL) {
            return Err(ServeError::Refused);
        }
        let mut body = Vec::new();
        for frame in 0..frames {
            if frame > 0 {
                socket.1 = deadline(self.timeout)?;
            }
            let mut stream = Stream::new(&mut tls, &mut socket);
            let mut request: Request = [0; BODY + command::SIZE];
            stream.read_exact(&mut request)?;
            if request[0] != PROBE && number(&request[34..42]) % 4 != id as u64 {
                return Err(ServeError::Refused);
            }
            let reply = if request[0] == BATCH {
                let len = payload_len(&request).ok_or(ServeError::Refused)?;
                body.resize(len, 0);
                stream.read_exact(&mut body)?;
                voter.handle_batch(&request, &body)
            } else {
                voter.handle(&request)
            }
            .map_err(ServeError::Storage)?
            .ok_or(ServeError::Refused)?;
            stream.write_all(&reply)?;
            stream.flush()?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub enum ServeError {
    Peer(io::Error),
    Refused,
    Storage(Error),
}
impl From<io::Error> for ServeError {
    fn from(e: io::Error) -> Self {
        Self::Peer(e)
    }
}
