//! A small blocking GitHub REST client for cloud files (it runs on the cloud worker thread, never
//! on the UI thread). Files live on `main` as `<Brand>/<Name>.lumen`; each version is a commit
//! there. A file someone has open also has a live branch `lumen-live/<key>`: its file `live.lumen`
//! is the latest quick save, and its head commit's message is the [`Note`] saying who hosts it and
//! where to join; the commit's date (GitHub's clock) tells how fresh that is. Quick saves are one
//! request each (GitHub allows about 500 writes an hour), and the branch starts over at each
//! version so they don't pile up.

use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

const API: &str = "https://api.github.com";
pub const FILE_EXT: &str = ".lumen";
pub const LIVE_PREFIX: &str = "lumen-live/";
const LIVE_FILE: &str = "live.lumen";

#[derive(Clone)]
pub struct GitHub {
    agent: ureq::Agent,
    token: String,
    /// `owner/name`.
    pub repo: String,
}

/// A live branch: its head, when GitHub made it (seconds since 1970) and its note.
#[derive(Clone, Debug)]
pub struct Live {
    pub head: String,
    pub committed: i64,
    pub note: Note,
}

/// Who hosts a file and where to join it.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Note {
    /// The file's path on `main` (`Brand/Name.lumen`).
    pub path: String,
    /// Who is hosting, as people see it.
    pub host: String,
    /// The hosting install (tells two copies of the app apart).
    pub install: String,
    /// Where to join (wss://…/?file=…&token=…); empty while the tunnel starts.
    pub url: String,
}

pub type Res<T> = Result<T, String>;

impl GitHub {
    pub fn new(repo: &str, token: &str) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .timeout_connect(Some(Duration::from_secs(15)))
            .http_status_as_error(false)
            .build();
        Self { agent: config.new_agent(), token: token.trim().to_string(), repo: normalize_repo(repo) }
    }

    fn url(&self, path: &str) -> String {
        format!("{API}/repos/{}/{path}", self.repo)
    }

    /// Send a request; `Ok((status, json, server_time))`.
    fn call(&self, method: &str, url: &str, body: Option<&Value>) -> Res<(u16, Value, i64)> {
        let auth = format!("Bearer {}", self.token);
        let resp = match (method, body) {
            ("GET", _) => self.agent.get(url).header("Authorization", &auth).header("Accept", "application/vnd.github+json").header("User-Agent", "Lumen").call(),
            ("DELETE", _) => self.agent.delete(url).header("Authorization", &auth).header("Accept", "application/vnd.github+json").header("User-Agent", "Lumen").call(),
            (m, b) => {
                let bytes = serde_json::to_vec(b.unwrap_or(&json!({}))).map_err(|e| e.to_string())?;
                let req = match m {
                    "POST" => self.agent.post(url),
                    "PATCH" => self.agent.patch(url),
                    _ => self.agent.put(url),
                };
                // A big file gets the time it needs on a slow line, not the fixed minute.
                req.config()
                    .timeout_global(Some(upload_time(bytes.len())))
                    .build()
                    .header("Authorization", &auth)
                    .header("Accept", "application/vnd.github+json")
                    .header("User-Agent", "Lumen")
                    .header("Content-Type", "application/json")
                    .send(&bytes[..])
            }
        }
        .map_err(reach_error)?;
        let status = resp.status().as_u16();
        let date = resp.headers().get("date").and_then(|d| d.to_str().ok()).and_then(parse_http_date).unwrap_or(0);
        let text = resp.into_body().read_to_string().unwrap_or_default();
        let v = serde_json::from_str(&text).unwrap_or(Value::Null);
        Ok((status, v, date))
    }

    fn ok(&self, method: &str, url: &str, body: Option<&Value>) -> Res<Value> {
        let (status, v, _) = self.call(method, url, body)?;
        if status >= 300 {
            return Err(error_of(status, &v));
        }
        Ok(v)
    }

    /// Check the token reaches the repository with write access.
    pub fn check(&self) -> Res<()> {
        let v = self.ok("GET", &format!("{API}/repos/{}", self.repo), None)?;
        if v["permissions"]["push"].as_bool() != Some(true) {
            return Err("the token can read this repository but not write to it (give it Contents: Read and write)".into());
        }
        Ok(())
    }

    fn main_head(&self) -> Res<(String, String)> {
        let r = self.ok("GET", &self.url("git/ref/heads/main"), None)?;
        let commit = r["object"]["sha"].as_str().ok_or("main has no commit")?.to_string();
        let c = self.ok("GET", &self.url(&format!("git/commits/{commit}")), None)?;
        let tree = c["tree"]["sha"].as_str().ok_or("main's commit has no tree")?.to_string();
        Ok((commit, tree))
    }

    /// Every cloud file on `main`: `Brand/Name.lumen` paths, and the brand folders (with or
    /// without files).
    pub fn list(&self) -> Res<(Vec<String>, Vec<String>)> {
        let (_, tree) = self.main_head()?;
        let t = self.ok("GET", &self.url(&format!("git/trees/{tree}?recursive=1")), None)?;
        let mut files = Vec::new();
        let mut brands = Vec::new();
        for e in t["tree"].as_array().into_iter().flatten() {
            let path = e["path"].as_str().unwrap_or_default();
            if path.starts_with('.') {
                continue;
            }
            match e["type"].as_str() {
                Some("tree") if !path.contains('/') => brands.push(path.to_string()),
                Some("blob") if path.ends_with(FILE_EXT) && path.matches('/').count() == 1 => files.push(path.to_string()),
                _ => {}
            }
        }
        files.sort_by_key(|p| p.to_lowercase());
        brands.sort_by_key(|p| p.to_lowercase());
        Ok((files, brands))
    }

    fn blob(&self, bytes: &[u8]) -> Res<String> {
        let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
        let v = self.ok("POST", &self.url("git/blobs"), Some(&json!({"content": b64, "encoding": "base64"})))?;
        v["sha"].as_str().map(str::to_string).ok_or_else(|| "GitHub didn't store the file".into())
    }

    /// Save a version of `path` on `main` (a commit with `message`); retries when someone else's
    /// commit landed first.
    pub fn commit_version(&self, path: &str, bytes: &[u8], message: &str) -> Res<()> {
        let blob = self.blob(bytes)?;
        for _ in 0..5 {
            let (head, tree) = self.main_head()?;
            let t = self.ok(
                "POST",
                &self.url("git/trees"),
                Some(&json!({"base_tree": tree, "tree": [{"path": path, "mode": "100644", "type": "blob", "sha": blob}]})),
            )?;
            let new_tree = t["sha"].as_str().ok_or("GitHub didn't make the tree")?;
            let c = self.ok("POST", &self.url("git/commits"), Some(&json!({"message": message, "tree": new_tree, "parents": [head]})))?;
            let commit = c["sha"].as_str().ok_or("GitHub didn't make the commit")?;
            let (status, v, _) = self.call("PATCH", &self.url("git/refs/heads/main"), Some(&json!({"sha": commit, "force": false})))?;
            if status < 300 {
                return Ok(());
            }
            if status != 422 {
                return Err(error_of(status, &v));
            }
            // Someone else saved a version in between: build on theirs.
        }
        Err("GitHub kept refusing the version (too many saves at once); it will try again".into())
    }

    /// The live branch of `key`: its head commit, when GitHub made it, and its note (`None` when
    /// the branch isn't there).
    pub fn live(&self, key: &str) -> Res<Option<Live>> {
        let (status, r, _) = self.call("GET", &self.url(&format!("git/ref/heads/{LIVE_PREFIX}{key}")), None)?;
        if status == 404 {
            return Ok(None);
        }
        if status >= 300 {
            return Err(error_of(status, &r));
        }
        let head = r["object"]["sha"].as_str().ok_or("the live branch has no commit")?.to_string();
        let c = self.ok("GET", &self.url(&format!("git/commits/{head}")), None)?;
        let committed = c["committer"]["date"].as_str().and_then(parse_iso).unwrap_or(0);
        let note = serde_json::from_str(c["message"].as_str().unwrap_or_default()).unwrap_or_default();
        Ok(Some(Live { head, committed, note }))
    }

    /// GitHub's clock now (seconds since 1970), to judge how fresh a note is.
    pub fn now(&self) -> Res<i64> {
        let (_, _, date) = self.call("GET", &format!("{API}/rate_limit"), None)?;
        Ok(date)
    }

    /// The bytes of `path` on branch `branch` (files up to 100 MB).
    fn raw(&self, path: &str, branch: &str) -> Res<Vec<u8>> {
        let url = format!("{}?ref={}", self.url(&format!("contents/{}", encode_path(path))), encode_path(branch));
        let resp = self
            .agent
            .get(&url)
            .config()
            .timeout_global(Some(upload_time(100 * 1024 * 1024)))
            .build()
            .header("Authorization", &format!("Bearer {}", self.token))
            .header("Accept", "application/vnd.github.raw+json")
            .header("User-Agent", "Lumen")
            .call()
            .map_err(reach_error)?;
        let status = resp.status().as_u16();
        let bytes = resp.into_body().with_config().limit(200 * 1024 * 1024).read_to_vec().map_err(|e| format!("the file didn't arrive whole: {e}"))?;
        if status >= 300 {
            return Err(error_of(status, &serde_json::from_slice(&bytes).unwrap_or(Value::Null)));
        }
        Ok(bytes)
    }

    /// Read a file's last version from `main`.
    pub fn read_main(&self, path: &str) -> Res<Vec<u8>> {
        self.raw(path, "main")
    }

    /// Read a file's last quick save from its live branch.
    pub fn read_live_file(&self, key: &str) -> Res<Vec<u8>> {
        self.raw(LIVE_FILE, &format!("{LIVE_PREFIX}{key}"))
    }

    /// Become the file's host: put a commit holding `file`, with `note` as its message, on the live
    /// branch. `after`: the head we found there (a stale host's), so this only lands when nobody
    /// else took over first; `None`: the branch must not exist yet. `Ok(None)` when someone beat
    /// us to it; else the quick save's blob id (for [`GitHub::quick_save`]).
    pub fn claim(&self, key: &str, note: &Note, file: &[u8], after: Option<&str>) -> Res<Option<String>> {
        let (commit, blob) = self.live_commit(note, file, after)?;
        let (status, v, _) = match after {
            None => self.call("POST", &self.url("git/refs"), Some(&json!({"ref": format!("refs/heads/{LIVE_PREFIX}{key}"), "sha": commit})))?,
            Some(_) => self.call("PATCH", &self.url(&format!("git/refs/heads/{LIVE_PREFIX}{key}")), Some(&json!({"sha": commit, "force": false})))?,
        };
        match status {
            s if s < 300 => Ok(Some(blob)),
            409 | 422 => Ok(None),
            s => Err(error_of(s, &v)),
        }
    }

    /// Start the live branch over (after a version is saved on `main`), so its quick saves don't
    /// pile up: one commit with no parent.
    pub fn restart_live(&self, key: &str, note: &Note, file: &[u8]) -> Res<String> {
        let (commit, blob) = self.live_commit(note, file, None)?;
        let (status, v, _) = self.call("PATCH", &self.url(&format!("git/refs/heads/{LIVE_PREFIX}{key}")), Some(&json!({"sha": commit, "force": true})))?;
        if status == 404 || status == 422 {
            let (s, v, _) = self.call("POST", &self.url("git/refs"), Some(&json!({"ref": format!("refs/heads/{LIVE_PREFIX}{key}"), "sha": commit})))?;
            if s >= 300 {
                return Err(error_of(s, &v));
            }
        } else if status >= 300 {
            return Err(error_of(status, &v));
        }
        Ok(blob)
    }

    fn live_commit(&self, note: &Note, file: &[u8], parent: Option<&str>) -> Res<(String, String)> {
        let blob = self.blob(file)?;
        let t = self.ok("POST", &self.url("git/trees"), Some(&json!({"tree": [{"path": LIVE_FILE, "mode": "100644", "type": "blob", "sha": blob}]})))?;
        let tree = t["sha"].as_str().ok_or("GitHub didn't make the tree")?;
        let message = serde_json::to_string(note).map_err(|e| e.to_string())?;
        let c = self.ok("POST", &self.url("git/commits"), Some(&json!({"message": message, "tree": tree, "parents": parent.into_iter().collect::<Vec<_>>()})))?;
        let commit = c["sha"].as_str().ok_or("GitHub didn't make the commit")?.to_string();
        Ok((commit, blob))
    }

    /// A quick save (and the host's sign of life): one request. `last`: the blob id of the
    /// previous quick save; `Ok(None)` when the branch holds something else now (someone took the
    /// file over), else the new blob id.
    pub fn quick_save(&self, key: &str, note: &Note, file: &[u8], last: &str) -> Res<Option<String>> {
        let body = json!({
            "message": serde_json::to_string(note).map_err(|e| e.to_string())?,
            "content": base64::engine::general_purpose::STANDARD.encode(file),
            "sha": last,
            "branch": format!("{LIVE_PREFIX}{key}"),
        });
        let (status, v, _) = self.call("PUT", &self.url(&format!("contents/{LIVE_FILE}")), Some(&body))?;
        match status {
            s if s < 300 => Ok(v["content"]["sha"].as_str().map(str::to_string)),
            404 | 409 | 422 => Ok(None),
            s => Err(error_of(s, &v)),
        }
    }

    /// End a file's live branch (its host closed it, after saving a version).
    pub fn end_live(&self, key: &str) -> Res<()> {
        let (status, v, _) = self.call("DELETE", &self.url(&format!("git/refs/heads/{LIVE_PREFIX}{key}")), None)?;
        if status < 300 || status == 404 || status == 422 {
            return Ok(());
        }
        Err(error_of(status, &v))
    }
}

/// How long sending (or reading) `bytes` may take: a minute, plus the time at 32 KB a second.
fn upload_time(bytes: usize) -> Duration {
    Duration::from_secs(60 + bytes as u64 / (32 * 1024))
}

fn reach_error(e: ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "GitHub took too long (the internet connection may be slow or down)".into(),
        ureq::Error::Io(_) | ureq::Error::BodyStalled => "the internet connection dropped".into(),
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => "GitHub couldn't be reached (check the internet connection)".into(),
        e => format!("GitHub couldn't be reached: {e}"),
    }
}

/// Percent-encode a repository path or branch for a URL (keeps `/`).
fn encode_path(p: &str) -> String {
    let mut out = String::new();
    for b in p.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `https://github.com/owner/name.git`, `owner/name` or `github.com/owner/name/` → `owner/name`.
pub fn normalize_repo(s: &str) -> String {
    let s = s.trim().trim_end_matches('/').trim_end_matches(".git");
    let s = s.split("github.com/").last().unwrap_or(s);
    let s = s.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches('/');
    s.split('/').take(2).collect::<Vec<_>>().join("/")
}

/// The live branch key of a file path: short, stable, safe in a branch name.
pub fn key_of(path: &str) -> String {
    // FNV-1a, 64 bits: stable across builds and machines (std's hasher isn't).
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn error_of(status: u16, v: &Value) -> String {
    let msg = v["message"].as_str().unwrap_or("");
    match status {
        401 => "GitHub refused the token (wrong, expired or revoked): make a new one".into(),
        403 if msg.to_lowercase().contains("rate limit") => "GitHub's limit on saves was reached; it will try again in a minute".into(),
        403 => format!("the token isn't allowed to do this ({msg}): give it Contents: Read and write on the repository"),
        404 => "the repository wasn't found (check its name, and that the token may use it)".into(),
        _ => format!("GitHub answered {status}: {msg}"),
    }
}

/// `2026-12-21T10:42:30Z` → seconds since 1970.
fn parse_iso(s: &str) -> Option<i64> {
    let s = s.trim().trim_end_matches('Z');
    let (date, time) = s.split_once('T')?;
    let mut d = date.split('-').map(|x| x.parse::<i64>());
    let (y, m, day) = (d.next()?.ok()?, d.next()?.ok()?, d.next()?.ok()?);
    let mut t = time.split(':').map(|x| x.parse::<i64>());
    let (h, mi, se) = (t.next()?.ok()?, t.next()?.ok()?, t.next().and_then(|r| r.ok()).unwrap_or(0));
    Some(days_from_civil(y, m, day) * 86_400 + h * 3600 + mi * 60 + se)
}

/// `Mon, 21 Dec 2026 10:42:30 GMT` → seconds since 1970.
pub(crate) fn parse_http_date(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() < 5 {
        return None;
    }
    let day: i64 = parts[1].parse().ok()?;
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().position(|m| *m == parts[2])? as i64 + 1;
    let year: i64 = parts[3].parse().ok()?;
    let mut t = parts[4].split(':').map(|x| x.parse::<i64>());
    let (h, mi, se) = (t.next()?.ok()?, t.next()?.ok()?, t.next()?.ok()?);
    Some(days_from_civil(year, month, day) * 86_400 + h * 3600 + mi * 60 + se)
}

/// Days since 1970-01-01 of a Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_names_and_dates() {
        assert_eq!(normalize_repo("https://github.com/Kawaii-Inosuke/lumen-files.git"), "Kawaii-Inosuke/lumen-files");
        assert_eq!(normalize_repo("Kawaii-Inosuke/lumen-files"), "Kawaii-Inosuke/lumen-files");
        assert_eq!(parse_iso("1970-01-02T00:00:01Z"), Some(86_401));
        assert_eq!(parse_http_date("Fri, 02 Jan 1970 00:00:01 GMT"), Some(86_401));
        assert_eq!(key_of("Aptiva/A.lumen").len(), 16);
    }
}
