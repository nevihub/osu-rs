//! The one HTTP client of this program: `ureq` 3 with rustls on `ring`, set up by `osu_update::ring_tls`.
//! It implements [`osu_skin::nuget::Downloader`], so tests swap it for a fake and never touch the network.

use osu_skin::nuget::Downloader;
use std::io::{Read, Write};
use std::time::Duration;

pub struct Http {
    agent: ureq::Agent,
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

impl Http {
    pub fn new() -> Self {
        // No total time limit (a package is 120 MB on a slow line); a stalled connection still ends after 30 s.
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .user_agent(osu_update::user_agent())
            .tls_config(osu_update::ring_tls())
            .build();
        Self { agent: config.into() }
    }
}

impl Downloader for Http {
    fn download(&self, url: &str, out: &mut dyn Write, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<(), String> {
        let mut resp = self.agent.get(url).call().map_err(|e| describe(&e))?;
        let total = resp.body().content_length();
        let mut reader = resp.body_mut().as_reader();
        let mut buf = vec![0u8; 256 * 1024];
        let mut done = 0u64;
        // The bar is told at most every 64 KiB: a redraw per read would cost more than the download.
        let mut told = 0u64;
        loop {
            let n = reader.read(&mut buf).map_err(|e| format!("the connection broke after {done} bytes: {e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| format!("cannot write the file: {e}"))?;
            done += n as u64;
            if done - told >= 64 * 1024 {
                told = done;
                progress(done, total);
            }
        }
        progress(done, total.or(Some(done)));
        match total {
            Some(t) if t != done => Err(format!("the connection ended after {done} of {t} bytes")),
            _ => Ok(()),
        }
    }
}

/// An error in the player's words: what was reached and what was not.
fn describe(e: &ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(code) => format!("the server answered HTTP {code}"),
        ureq::Error::HostNotFound => "the server's name was not found (no internet connection?)".to_string(),
        ureq::Error::ConnectionFailed => "the connection failed (no internet connection?)".to_string(),
        ureq::Error::Timeout(_) => "the server did not answer in time".to_string(),
        other => other.to_string(),
    }
}
