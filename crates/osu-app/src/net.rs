//! The skin-package download: the one HTTP client of `osu-update` (`osu_update::make_agent`, `ureq` 3 with rustls
//! on `ring`), with this download's own timeouts below.
//! It implements [`osu_skin::nuget::Downloader`], so tests swap it for a fake and never touch the network.

use osu_skin::nuget::Downloader;
use std::io::{Read, Write};
use std::time::Duration;

pub struct Http {
    agent: osu_update::Agent,
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

impl Http {
    pub fn new() -> Self {
        // No total time limit (a package is 120 MB on a slow line); a stalled connection still ends after 30 s.
        let agent = osu_update::make_agent(
            &osu_update::user_agent(),
            osu_update::AgentConfig { timeout_connect: Some(Duration::from_secs(15)), timeout_per_read: Some(Duration::from_secs(30)), ..osu_update::AgentConfig::default() },
        );
        Self { agent }
    }
}

impl Downloader for Http {
    fn download(&self, url: &str, out: &mut dyn Write, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<(), String> {
        let mut resp = self.agent.get(url).call().map_err(|e| osu_update::describe_error(&e))?;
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
