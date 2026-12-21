//! A Cloudflare quick tunnel: a public `https://….trycloudflare.com` address that reaches a port on
//! this computer, with no account and nothing to pay. `cloudflared` is fetched once into a
//! `tools` folder beside the app and runs with no window; the tunnel ends with the [`Tunnel`].

use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

const DOWNLOAD: &str = "https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-windows-amd64.exe";

pub struct Tunnel {
    child: Child,
    /// The public address once cloudflared has said it (`https://….trycloudflare.com`).
    address: Arc<Mutex<Option<String>>>,
    /// Why it stopped, if it did.
    error: Arc<Mutex<Option<String>>>,
}

impl Tunnel {
    /// Open a tunnel to `127.0.0.1:port` (blocking while cloudflared is fetched the first time).
    pub fn open(port: u16) -> Result<Self, String> {
        let exe = cloudflared()?;
        let mut cmd = Command::new(exe);
        cmd.args(["tunnel", "--no-autoupdate", "--url", &format!("http://127.0.0.1:{port}")])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = cmd.spawn().map_err(|e| format!("the tunnel couldn't start: {e}"))?;
        let address = Arc::new(Mutex::new(None));
        let error = Arc::new(Mutex::new(None));
        for pipe in [child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>), child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>)]
            .into_iter()
            .flatten()
        {
            let (address, error) = (address.clone(), error.clone());
            std::thread::Builder::new()
                .name("lumen-tunnel".into())
                .spawn(move || {
                    for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                        if let Some(a) = find_address(&line) {
                            address.lock().unwrap().get_or_insert(a);
                        } else if line.contains(" ERR ") && line.to_lowercase().contains("failed to") && address.lock().unwrap().is_none() {
                            *error.lock().unwrap() = Some(line.chars().take(200).collect());
                        }
                    }
                })
                .ok();
        }
        Ok(Self { child, address, error })
    }

    pub fn address(&self) -> Option<String> {
        self.address.lock().unwrap().clone()
    }

    /// Why the tunnel isn't working, if it isn't.
    pub fn failed(&mut self) -> Option<String> {
        if let Ok(Some(status)) = self.child.try_wait() {
            return Some(self.error.lock().unwrap().clone().unwrap_or_else(|| format!("the tunnel stopped ({status})")));
        }
        None
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `https://name.trycloudflare.com` in a line of cloudflared's output.
fn find_address(line: &str) -> Option<String> {
    let at = line.find("https://")?;
    let rest = &line[at..];
    let end = rest.find(|c: char| c.is_whitespace() || c == '|').unwrap_or(rest.len());
    let url = rest[..end].trim_end_matches('/');
    (url.ends_with(".trycloudflare.com") && !url.contains("api.trycloudflare.com")).then(|| url.to_string())
}

/// cloudflared beside the app (fetched the first time).
fn cloudflared() -> Result<PathBuf, String> {
    let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("tools"))).ok_or("the app's folder wasn't found")?;
    let exe = dir.join(if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" });
    if exe.is_file() {
        return Ok(exe);
    }
    if !cfg!(windows) {
        // Elsewhere it comes from the system's packages.
        return Ok(PathBuf::from("cloudflared"));
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(300))).build().new_agent();
    let resp = agent.get(DOWNLOAD).header("User-Agent", "Lumen").call().map_err(|e| format!("the tunnel tool couldn't be fetched: {e}"))?;
    let bytes = resp.into_body().with_config().limit(200 * 1024 * 1024).read_to_vec().map_err(|e| format!("the tunnel tool didn't arrive whole: {e}"))?;
    if bytes.len() < 1_000_000 || &bytes[..2] != b"MZ" {
        return Err("the tunnel tool that arrived isn't a program".into());
    }
    let part = exe.with_extension("part");
    std::fs::write(&part, &bytes).map_err(|e| format!("couldn't save the tunnel tool: {e}"))?;
    std::fs::rename(&part, &exe).map_err(|e| format!("couldn't save the tunnel tool: {e}"))?;
    Ok(exe)
}

#[cfg(test)]
mod tests {
    #[test]
    fn finds_the_address() {
        let line = "2026-12-21T10:00:00Z INF |  https://quiet-river-abc.trycloudflare.com                                 |";
        assert_eq!(super::find_address(line).as_deref(), Some("https://quiet-river-abc.trycloudflare.com"));
        assert_eq!(super::find_address("INF Requesting new quick Tunnel on trycloudflare.com..."), None);
    }
}
