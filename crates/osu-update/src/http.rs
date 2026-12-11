//! The two web calls the updater makes, behind a trait so tests never touch the network.

use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    /// The server answered, with a status other than 2xx (404 while the repository is private).
    #[error("HTTP status {0}")]
    Status(u16),
    #[error("network: {0}")]
    Network(String),
    #[error("write: {0}")]
    Write(String),
    /// The progress callback said stop.
    #[error("cancelled")]
    Cancelled,
}

pub trait Http: Send + Sync {
    /// `GET url`, the body as text (at most `limit` bytes).
    fn get_text(&self, url: &str, limit: u64) -> Result<String, HttpError>;

    /// `GET url`, the body written to `sink`. `progress(received, total)` runs after each chunk; returning `false` stops the download
    /// with [`HttpError::Cancelled`].
    fn download(&self, url: &str, sink: &mut dyn Write, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), HttpError>;
}

/// The TLS setup of every web call osu-rs makes: rustls with the `ring` provider and the bundled Mozilla roots. One provider for the
/// whole program keeps the C library `aws-lc-rs` (ureq's default) out of the build.
pub fn ring_tls() -> ureq::tls::TlsConfig {
    // deprecated only for its missing post-quantum key exchange
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::Rustls).unversioned_rustls_crypto_provider(provider).build()
}

/// The `User-Agent` of every web call: `osu-rs/<version>` (`osu-rs/dev` for a build without a version stamp), nothing about the user.
pub fn user_agent() -> String {
    format!("osu-rs/{}", crate::BUILD_VERSION.unwrap_or("dev"))
}

/// The one `ureq` agent type of the program; callers build it only through [`make_agent`] (the direct `ureq`
/// dependency lives in this crate alone).
pub type Agent = ureq::Agent;

/// Per-caller settings of [`make_agent`]. `None` leaves `ureq`'s own default in place, exactly as a caller that
/// never set the option behaved before there was one factory.
#[derive(Clone, Copy, Debug, Default)]
pub struct AgentConfig {
    pub https_only: bool,
    /// `None`: `ureq`'s default (errors on a non-2xx status).
    pub http_status_as_error: Option<bool>,
    pub max_redirects: Option<u32>,
    pub timeout_connect: Option<Duration>,
    pub timeout_per_read: Option<Duration>,
    pub timeout_recv_response: Option<Duration>,
}

/// Builds the program's HTTP client: `ureq` 3 with rustls (the `ring` provider and the bundled Mozilla roots: no OS
/// certificate store, no C++ runtime), one TLS setup and the given `User-Agent` for every web call. There is never
/// a total time limit; each caller keeps its own connect/per-read/receive timeouts and redirect limit.
pub fn make_agent(user_agent: &str, config: AgentConfig) -> Agent {
    let mut builder = ureq::Agent::config_builder().user_agent(user_agent).tls_config(ring_tls()).https_only(config.https_only);
    if let Some(v) = config.http_status_as_error {
        builder = builder.http_status_as_error(v);
    }
    if let Some(n) = config.max_redirects {
        builder = builder.max_redirects(n);
    }
    if config.timeout_connect.is_some() {
        builder = builder.timeout_connect(config.timeout_connect);
    }
    if config.timeout_per_read.is_some() {
        builder = builder.timeout_per_read(config.timeout_per_read);
    }
    if config.timeout_recv_response.is_some() {
        builder = builder.timeout_recv_response(config.timeout_recv_response);
    }
    builder.build().into()
}

/// A `ureq` error in the player's words: what was reached and what was not.
pub fn describe_error(e: &ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(code) => format!("the server answered HTTP {code}"),
        ureq::Error::HostNotFound => "the server's name was not found (no internet connection?)".to_string(),
        ureq::Error::ConnectionFailed => "the connection failed (no internet connection?)".to_string(),
        ureq::Error::Timeout(_) => "the server did not answer in time".to_string(),
        other => other.to_string(),
    }
}

/// `ureq` 3 with rustls (the `ring` provider and the bundled Mozilla roots: no OS certificate store, no C++ runtime).
pub struct UreqHttp {
    agent: ureq::Agent,
}

impl UreqHttp {
    /// `user_agent` is the whole `User-Agent` header: `osu-rs/<version>` and nothing about the user.
    pub fn new(user_agent: &str) -> UreqHttp {
        let agent = make_agent(
            user_agent,
            AgentConfig {
                https_only: true,
                http_status_as_error: Some(false),
                max_redirects: Some(5),
                timeout_connect: Some(Duration::from_secs(10)),
                timeout_per_read: Some(Duration::from_secs(20)),
                ..AgentConfig::default()
            },
        );
        UreqHttp { agent }
    }
}

fn net(e: ureq::Error) -> HttpError {
    HttpError::Network(e.to_string())
}

impl Http for UreqHttp {
    fn get_text(&self, url: &str, limit: u64) -> Result<String, HttpError> {
        let mut resp = self.agent.get(url).header("Accept", "application/vnd.github+json").call().map_err(net)?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(HttpError::Status(status));
        }
        resp.body_mut().with_config().limit(limit).read_to_string().map_err(net)
    }

    fn download(&self, url: &str, sink: &mut dyn Write, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), HttpError> {
        let mut resp = self.agent.get(url).call().map_err(net)?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(HttpError::Status(status));
        }
        let total = resp.body().content_length();
        let mut reader = resp.body_mut().with_config().limit(1 << 30).reader();
        let mut buf = vec![0u8; 64 * 1024];
        let mut received = 0u64;
        loop {
            let n = reader.read(&mut buf).map_err(|e| HttpError::Network(e.to_string()))?;
            if n == 0 {
                return Ok(());
            }
            sink.write_all(&buf[..n]).map_err(|e| HttpError::Write(e.to_string()))?;
            received += n as u64;
            if !progress(received, total) {
                return Err(HttpError::Cancelled);
            }
        }
    }
}
