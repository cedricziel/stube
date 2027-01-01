//! Synthetic local HTTPS server and scripted lookup for the egress tests.
#![expect(
    missing_docs,
    clippy::expect_used,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    clippy::return_self_not_must_use,
    reason = "test-only helpers mirror the unit tests of the guarded client"
)]

use std::collections::{BTreeMap, VecDeque};
use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

use crate::resolver::{Lookup, LookupFuture};

const CA_PEM: &str = include_str!("../tests/fixtures/ca.pem");
const CERT_PEM: &str = include_str!("../tests/fixtures/cert.pem");
const KEY_PEM: &str = include_str!("../tests/fixtures/key.pem");

pub fn roots() -> rustls::RootCertStore {
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(CA_PEM.as_bytes()).expect("CA certificate"))
        .expect("test certificate");
    roots
}

fn server_config() -> Arc<rustls::ServerConfig> {
    #[expect(
        deprecated,
        reason = "ring, as for sqlx: aws-lc-rs needs a C toolchain"
    )]
    let provider = rustls::crypto::ring::default_provider();
    let cert = CertificateDer::from_pem_slice(CERT_PEM.as_bytes()).expect("leaf certificate");
    let key = PrivateKeyDer::from_pem_slice(KEY_PEM.as_bytes()).expect("leaf private key");
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .expect("TLS versions")
        .with_no_client_auth()
        .with_single_cert(vec![cert], key)
        .expect("test certificate and key");
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Arc::new(config)
}

/// A request the server received.
#[derive(Debug, Clone)]
pub struct Recorded {
    pub method: String,
    pub target: String,
    pub headers: BTreeMap<String, String>,
}

/// The body a test server writes.
#[derive(Debug, Clone)]
pub enum Body {
    Fixed(Vec<u8>),
    Chunked(Vec<Vec<u8>>),
    /// Writes `Content-Length` but closes without sending a body.
    Declared(usize),
    /// Writes `Content-Length` and fewer bytes, then closes.
    Truncated {
        declared: usize,
        bytes: Vec<u8>,
    },
}

/// One reply from the test server.
#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Body,
    pub delay: Duration,
}

impl Reply {
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body: Body::Fixed(body.into()),
            delay: Duration::ZERO,
        }
    }

    pub fn status(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Body::Fixed(body.into()),
            delay: Duration::ZERO,
        }
    }

    pub fn redirect(location: &str) -> Self {
        Self {
            status: 302,
            headers: vec![("Location".into(), location.into())],
            body: Body::Fixed(Vec::new()),
            delay: Duration::ZERO,
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn body(mut self, body: Body) -> Self {
        self.body = body;
        self
    }

    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

type Handler = dyn Fn(&Recorded) -> Reply + Send + Sync;

/// A local HTTPS server on an ephemeral port of `ip`.
#[derive(Debug)]
pub struct TestServer {
    addr: SocketAddr,
    requests: Arc<Mutex<Vec<Recorded>>>,
    connections: Arc<AtomicUsize>,
}

impl TestServer {
    pub fn start(
        ip: Ipv4Addr,
        handler: impl Fn(&Recorded) -> Reply + Send + Sync + 'static,
    ) -> Self {
        let listener = TcpListener::bind((ip, 0)).expect("bind local test HTTPS port");
        let addr = listener.local_addr().expect("local test address");
        let config = server_config();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let connections = Arc::new(AtomicUsize::new(0));
        let handler: Arc<Handler> = Arc::new(handler);
        let recorded = Arc::clone(&requests);
        let accepted = Arc::clone(&connections);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                accepted.fetch_add(1, Ordering::SeqCst);
                let config = Arc::clone(&config);
                let handler = Arc::clone(&handler);
                let recorded = Arc::clone(&recorded);
                std::thread::spawn(move || {
                    let _ = serve_connection(stream, config, &handler, &recorded);
                });
            }
        });
        Self {
            addr,
            requests,
            connections,
        }
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn requests(&self) -> Vec<Recorded> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }
}

fn serve_connection(
    stream: TcpStream,
    config: Arc<rustls::ServerConfig>,
    handler: &Arc<Handler>,
    recorded: &Mutex<Vec<Recorded>>,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let connection = rustls::ServerConnection::new(config)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let mut tls = rustls::StreamOwned::new(connection, stream);
    let Some(request) = read_request(&mut tls)? else {
        return Ok(());
    };
    recorded
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(request.clone());
    let reply = handler(&request);
    if !reply.delay.is_zero() {
        std::thread::sleep(reply.delay);
    }
    write_reply(&mut tls, &reply)
}

fn read_request(
    stream: &mut rustls::StreamOwned<rustls::ServerConnection, TcpStream>,
) -> std::io::Result<Option<Recorded>> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 1024];
    while !bytes.windows(4).any(|window| window == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) => return Ok(None),
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(None);
            }
            Err(error) => return Err(error),
        }
        if bytes.len() > 64 * 1024 {
            return Ok(None);
        }
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.split("\r\n");
    let Some(first) = lines.next() else {
        return Ok(None);
    };
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let target = parts.next().unwrap_or_default().to_owned();
    let headers = lines
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect();
    Ok(Some(Recorded {
        method,
        target,
        headers,
    }))
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Status",
    }
}

fn write_reply(
    stream: &mut rustls::StreamOwned<rustls::ServerConnection, TcpStream>,
    reply: &Reply,
) -> std::io::Result<()> {
    use std::fmt::Write as _;

    let mut head = format!("HTTP/1.1 {} {}\r\n", reply.status, reason(reply.status));
    for (name, value) in &reply.headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    let chunked = matches!(reply.body, Body::Chunked(_));
    if chunked {
        head.push_str("Transfer-Encoding: chunked\r\n");
    } else {
        let len = match &reply.body {
            Body::Fixed(bytes) => bytes.len(),
            Body::Declared(len) => *len,
            Body::Truncated { declared, .. } => *declared,
            Body::Chunked(_) => unreachable!(),
        };
        let _ = writeln!(head, "Content-Length: {len}");
    }
    head.push_str("Connection: close\r\n\r\n");
    stream.write_all(head.as_bytes())?;
    stream.flush()?;
    match &reply.body {
        Body::Fixed(bytes) | Body::Truncated { bytes, .. } => {
            let _ = stream.write_all(bytes);
        }
        Body::Declared(_) => {}
        Body::Chunked(chunks) => {
            for chunk in chunks {
                if stream
                    .write_all(format!("{:x}\r\n", chunk.len()).as_bytes())
                    .is_err()
                {
                    return Ok(());
                }
                if stream.write_all(chunk).is_err() || stream.write_all(b"\r\n").is_err() {
                    return Ok(());
                }
            }
            let _ = stream.write_all(b"0\r\n\r\n");
        }
    }
    let _ = stream.flush();
    Ok(())
}

/// A scripted host lookup for egress tests.
#[derive(Debug, Default)]
pub struct TestLookup {
    answers: Mutex<BTreeMap<String, VecDeque<Vec<SocketAddr>>>>,
    calls: Mutex<BTreeMap<String, usize>>,
}

impl TestLookup {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn answer<I, S>(self: &Arc<Self>, host: &str, addresses: I) -> Arc<Self>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let parsed = addresses
            .into_iter()
            .map(|address| address.as_ref().parse().expect("socket address"))
            .collect::<Vec<SocketAddr>>();
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(host.to_owned())
            .or_default()
            .push_back(parsed);
        Arc::clone(self)
    }

    pub fn calls(&self, host: &str) -> usize {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(host)
            .copied()
            .unwrap_or_default()
    }
}

impl Lookup for TestLookup {
    fn lookup<'a>(&'a self, host: &'a str) -> LookupFuture<'a> {
        let host_owned = host.to_owned();
        Box::pin(async move {
            *self
                .calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(host_owned.clone())
                .or_default() += 1;
            let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(queue) = answers.get_mut(&host_owned) else {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "no test answer",
                ));
            };
            let answer = if queue.len() > 1 {
                queue.pop_front().expect("queue has at least two answers")
            } else {
                queue.front().cloned().unwrap_or_default()
            };
            Ok(answer)
        })
    }
}

pub fn loopback_ip(last: u8) -> Ipv4Addr {
    Ipv4Addr::new(127, 0, 1, last)
}
