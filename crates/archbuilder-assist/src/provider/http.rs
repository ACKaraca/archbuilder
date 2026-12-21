//! The transport over the network: blocking HTTP/1.1 with TLS, on a thread of its own so that a
//! request can be stopped at any moment.

use std::io::Read;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use arc_base::{Cancel, Error, Result};
use ureq::tls::{Certificate, RootCerts, TlsConfig, TlsProvider};

use super::{Head, Transport, codes};

/// The time limits of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    /// Until the connection is open.
    pub connect: Duration,
    /// Without any byte of the answer. A streamed answer sends signs of life in between.
    pub silence: Duration,
    /// The whole request.
    pub total: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(10),
            silence: Duration::from_secs(300),
            total: Duration::from_secs(900),
        }
    }
}

/// The network transport. No redirects are followed and answers are never compressed.
pub struct Http {
    agent: ureq::Agent,
    /// For addresses on this machine: never through a proxy.
    local: ureq::Agent,
    timeouts: Timeouts,
}

impl Http {
    /// A transport that trusts the certificates the operating system trusts.
    #[must_use]
    pub fn new(timeouts: Timeouts) -> Self {
        let certificates = rustls_native_certs::load_native_certs().certs;
        let roots: Vec<Certificate<'static>> = certificates
            .iter()
            .map(|der| Certificate::from_der(der.as_ref()).to_owned())
            .collect();
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::new_with_certs(&roots))
            .unversioned_rustls_crypto_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            .build();
        let config = || {
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .max_redirects(0)
                .max_redirects_will_error(false)
                .timeout_connect(Some(timeouts.connect))
                .timeout_global(Some(timeouts.total))
                .user_agent("archbuilder")
                .tls_config(tls.clone())
        };
        Self {
            agent: config().build().into(),
            local: config().proxy(None).build().into(),
            timeouts,
        }
    }
}

impl Default for Http {
    fn default() -> Self {
        Self::new(Timeouts::default())
    }
}

/// What the request thread reports.
enum Part {
    Head(Head),
    Bytes(Vec<u8>),
    End,
    Failed(Error),
}

impl Transport for Http {
    fn post(
        &self,
        url: &str,
        headers: &[(&str, String)],
        body: Vec<u8>,
        cancel: &Cancel,
        sink: &mut dyn FnMut(Head, &[u8]) -> Result<()>,
    ) -> Result<Head> {
        cancel.check()?;
        let agent = if url.starts_with("https:") {
            &self.agent
        } else {
            &self.local
        };
        let mut request = agent.post(url);
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        // A bounded channel: the thread waits when the reader is slower, and ends at the next
        // piece once the reader has gone.
        let (sender, parts) = sync_channel(16);
        std::thread::Builder::new()
            .name("assist-http".to_owned())
            .spawn(move || run(request, &body, &sender))
            .map_err(|e| Error::new(codes::UNREACHABLE).with_source(e))?;
        self.receive(&parts, cancel, sink)
    }
}

impl Http {
    fn receive(
        &self,
        parts: &Receiver<Part>,
        cancel: &Cancel,
        sink: &mut dyn FnMut(Head, &[u8]) -> Result<()>,
    ) -> Result<Head> {
        let started = Instant::now();
        let mut heard = started;
        let mut head = Head::default();
        loop {
            cancel.check()?;
            match parts.recv_timeout(Duration::from_millis(50)) {
                Ok(Part::Head(h)) => head = h,
                Ok(Part::Bytes(bytes)) => sink(head, &bytes)?,
                Ok(Part::End) => return Ok(head),
                Ok(Part::Failed(error)) => return Err(error),
                Err(RecvTimeoutError::Timeout) => {
                    if heard.elapsed() > self.timeouts.silence
                        || started.elapsed() > self.timeouts.total
                    {
                        return Err(Error::new(codes::TIMEOUT));
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Err(Error::new(codes::UNREACHABLE)),
            }
            heard = Instant::now();
        }
    }
}

/// Runs the request. A failed send means that nobody listens any more, so the thread ends.
fn run(
    request: ureq::RequestBuilder<ureq::typestate::WithBody>,
    body: &[u8],
    to: &SyncSender<Part>,
) {
    let last = match exchange(request, body, to) {
        Ok(()) => Part::End,
        Err(error) => Part::Failed(error),
    };
    let _ = to.send(last);
}

fn exchange(
    request: ureq::RequestBuilder<ureq::typestate::WithBody>,
    body: &[u8],
    to: &SyncSender<Part>,
) -> Result<()> {
    let mut answer = request.send(body).map_err(failed)?;
    let header = |name: &str| answer.headers().get(name).and_then(|v| v.to_str().ok());
    let head = Head {
        status: answer.status().as_u16(),
        events: header("content-type").is_some_and(|t| t.starts_with("text/event-stream")),
        retry_after: header("retry-after")
            .and_then(|v| v.trim().parse().ok())
            .map(Duration::from_secs),
    };
    if to.send(Part::Head(head)).is_err() {
        return Ok(());
    }
    let mut reader = answer.body_mut().as_reader();
    let mut buffer = vec![0_u8; 16 * 1024];
    loop {
        let read = reader.read(&mut buffer).map_err(|e| failed(e.into()))?;
        let Some(bytes) = buffer.get(..read).filter(|b| !b.is_empty()) else {
            return Ok(());
        };
        if to.send(Part::Bytes(bytes.to_vec())).is_err() {
            return Ok(());
        }
    }
}

/// The error of a request that got no complete answer.
fn failed(error: ureq::Error) -> Error {
    let timed_out = matches!(&error, ureq::Error::Timeout(_))
        || matches!(&error, ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::TimedOut);
    let code = if timed_out {
        codes::TIMEOUT
    } else {
        codes::UNREACHABLE
    };
    Error::new(code).with_source(error)
}
