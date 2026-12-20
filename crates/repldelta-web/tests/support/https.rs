use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use openssl::asn1::Asn1Time;
use openssl::hash::MessageDigest;
use openssl::pkey::PKey;
use openssl::rsa::Rsa;
use openssl::ssl::{SslAcceptor, SslMethod};
use openssl::x509::extension::{BasicConstraints, SubjectAlternativeName};
use openssl::x509::{X509, X509NameBuilder};
use reqwest::Certificate;

use super::support::TestResult;

pub(super) struct Reply {
    pub status: &'static str,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

pub(super) struct Request {
    pub method: String,
    pub target: String,
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

pub(super) struct Platform {
    pub origin: String,
    pub root: Certificate,
    requests: mpsc::Receiver<TestResult<Request>>,
    stop: Arc<AtomicBool>,
    server: Option<JoinHandle<()>>,
}

impl Platform {
    pub fn start<const N: usize>(replies: impl FnOnce(&str) -> [Reply; N]) -> TestResult<Self> {
        let (acceptor, root) = tls()?;
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let origin = format!("https://{}", listener.local_addr()?);
        listener.set_nonblocking(true)?;

        let (captured, requests) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let active = Arc::clone(&stop);
        let mut replies: VecDeque<_> = replies(&origin).into_iter().collect();
        let server = thread::spawn(move || {
            while !active.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let reply = replies.pop_front().unwrap_or_else(|| Reply {
                            status: "500 Internal Server Error",
                            headers: Vec::new(),
                            body: String::new(),
                        });
                        if captured.send(exchange(&acceptor, stream, reply)).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => {
                        let _ = captured.send(Err(error.into()));
                        break;
                    }
                }
            }
        });
        Ok(Self {
            origin,
            root,
            requests,
            stop,
            server: Some(server),
        })
    }

    pub fn request(&self) -> TestResult<Request> {
        self.requests.recv_timeout(Duration::from_secs(3))?
    }
}

impl Drop for Platform {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

fn tls() -> TestResult<(SslAcceptor, Certificate)> {
    let root_key = PKey::from_rsa(Rsa::generate(2048)?)?;
    let private_key = PKey::from_rsa(Rsa::generate(2048)?)?;
    let mut name = X509NameBuilder::new()?;
    name.append_entry_by_text("CN", "Synthetic AGS fixture")?;
    let name = name.build();
    let not_before = Asn1Time::days_from_now(0)?;
    let not_after = Asn1Time::days_from_now(1)?;
    let mut root = X509::builder()?;
    root.set_version(2)?;
    root.set_subject_name(&name)?;
    root.set_issuer_name(&name)?;
    root.set_pubkey(&root_key)?;
    root.set_not_before(&not_before)?;
    root.set_not_after(&not_after)?;
    root.append_extension(BasicConstraints::new().critical().ca().build()?)?;
    root.sign(&root_key, MessageDigest::sha256())?;
    let root = root.build();

    let mut host = X509NameBuilder::new()?;
    host.append_entry_by_text("CN", "127.0.0.1")?;
    let host = host.build();
    let mut certificate = X509::builder()?;
    certificate.set_version(2)?;
    certificate.set_subject_name(&host)?;
    certificate.set_issuer_name(&name)?;
    certificate.set_pubkey(&private_key)?;
    certificate.set_not_before(&not_before)?;
    certificate.set_not_after(&not_after)?;
    let subject_alt_name = SubjectAlternativeName::new()
        .ip("127.0.0.1")
        .build(&certificate.x509v3_context(Some(&root), None))?;
    certificate.append_extension(subject_alt_name)?;
    certificate.sign(&root_key, MessageDigest::sha256())?;
    let certificate = certificate.build();

    let mut acceptor = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls_server())?;
    acceptor.set_private_key(&private_key)?;
    acceptor.set_certificate(&certificate)?;
    let root = Certificate::from_der(&root.to_der()?)?;
    Ok((acceptor.build(), root))
}

fn exchange(acceptor: &SslAcceptor, stream: TcpStream, reply: Reply) -> TestResult<Request> {
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut stream = BufReader::new(acceptor.accept(stream)?);
    let mut line = String::new();
    stream.read_line(&mut line)?;
    let mut start = line.split_ascii_whitespace();
    let method = start.next().ok_or("missing HTTP method")?.to_owned();
    let target = start.next().ok_or("missing HTTP target")?.to_owned();
    let mut headers = BTreeMap::new();
    loop {
        line.clear();
        if stream.read_line(&mut line)? == 0 {
            return Err("request ended in the headers".into());
        }
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').ok_or("invalid HTTP header")?;
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let length = headers.get("content-length").map_or("0", String::as_str);
    let mut body = vec![0; length.parse()?];
    stream.read_exact(&mut body)?;

    let stream = stream.get_mut();
    write!(
        stream,
        "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.status,
        reply.body.len()
    )?;
    for (name, value) in reply.headers {
        write!(stream, "{name}: {value}\r\n")?;
    }
    write!(stream, "\r\n{}", reply.body)?;
    stream.flush()?;
    Ok(Request {
        method,
        target,
        headers,
        body: String::from_utf8(body)?,
    })
}
