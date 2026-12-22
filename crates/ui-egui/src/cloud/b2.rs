//! A small blocking client for the team's file storage: a private Backblaze B2 bucket reached
//! through its S3-compatible API (requests signed with AWS Signature Version 4). It runs on the
//! cloud worker thread, never on the UI thread.
//!
//! The bucket keeps every version of a file name, and the key Lumen carries can read, list and
//! write but never delete: nothing Lumen does can destroy a stored file. Old copies are cleaned up
//! by the bucket's own lifecycle rules (see `store`).

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ring::{digest, hmac};

use super::github::Res;

/// Where the team's files are kept: an S3 endpoint, a bucket and a key for it.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Storage {
    /// `s3.<region>.backblazeb2.com`.
    #[serde(rename = "e")]
    pub endpoint: String,
    #[serde(rename = "b")]
    pub bucket: String,
    #[serde(rename = "i")]
    pub key_id: String,
    #[serde(rename = "k")]
    pub key: String,
}

impl Storage {
    pub fn ready(&self) -> bool {
        [&self.endpoint, &self.bucket, &self.key_id, &self.key].iter().all(|s| !s.trim().is_empty())
    }
}

/// The slowest upload or download speed a transfer is given time for (32 KB a second), on top of
/// [`BASE_SECS`]: a big file on a slow line gets the time it needs instead of a fixed minute.
const SLOWEST_BYTES_PER_SEC: u64 = 32 * 1024;
const BASE_SECS: u64 = 60;
/// The largest single object read back (the design part of a file, or one image).
const MAX_OBJECT: u64 = 2 * 1024 * 1024 * 1024;

pub struct B2 {
    agent: ureq::Agent,
    s: Storage,
    host: String,
    region: String,
    /// Seconds to add to this computer's clock (the storage refuses requests signed more than 15
    /// minutes off its own time; a wrong clock is corrected from its answer).
    skew: AtomicI64,
}

/// An answer: status, headers wanted, body.
struct Answer {
    status: u16,
    version: String,
    date: Option<i64>,
    body: Vec<u8>,
}

impl B2 {
    pub fn new(s: &Storage) -> Self {
        let config = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(20))).http_status_as_error(false).build();
        let host = s.endpoint.trim().trim_start_matches("https://").trim_end_matches('/').to_string();
        // s3.eu-central-003.backblazeb2.com → eu-central-003
        let region = host.split('.').nth(1).unwrap_or("us-east-1").to_string();
        Self { agent: config.new_agent(), s: s.clone(), host, region, skew: AtomicI64::new(0) }
    }

    fn url(&self, object: &str, query: &str) -> String {
        let q = if query.is_empty() { String::new() } else { format!("?{query}") };
        format!("https://{}/{}/{}{q}", self.host, encode(&self.s.bucket), encode_key(object))
    }

    /// Sign and send one request. A dropped connection or a busy storage is tried again (every
    /// request Lumen makes can be repeated safely: names are by content), and once more with a
    /// corrected clock when the storage says this computer's time is off.
    fn send(&self, method: &str, object: &str, query: &str, body: &[u8], expect: u64) -> Res<Answer> {
        let mut answer = None;
        for (attempt, wait) in [0u64, 2, 5].into_iter().enumerate() {
            std::thread::sleep(Duration::from_secs(wait));
            match self.send_once(method, object, query, body, expect) {
                Ok(a) if a.status >= 500 && attempt < 2 => answer = Some(Ok(a)),
                Ok(a) => {
                    answer = Some(Ok(a));
                    break;
                }
                Err(e) => answer = Some(Err(e)),
            }
        }
        let mut answer = answer.unwrap_or_else(|| Err("the file storage couldn't be reached".into()))?;
        if answer.status == 403 && String::from_utf8_lossy(&answer.body).contains("RequestTimeTooSkewed") {
            if let Some(server) = answer.date {
                self.skew.store(server - now_secs(0), Ordering::Relaxed);
                answer = self.send_once(method, object, query, body, expect)?;
            }
        }
        Ok(answer)
    }

    /// `expect`: about how many bytes come back (a download's size), for its time limit.
    fn send_once(&self, method: &str, object: &str, query: &str, body: &[u8], expect: u64) -> Res<Answer> {
        let now = now_secs(self.skew.load(Ordering::Relaxed));
        let (amz_date, day) = amz_dates(now);
        let payload = hex(digest::digest(&digest::SHA256, body).as_ref());
        let path = format!("/{}/{}", encode(&self.s.bucket), encode_key(object));
        let headers = format!("host:{}\nx-amz-content-sha256:{payload}\nx-amz-date:{amz_date}\n", self.host);
        let signed = "host;x-amz-content-sha256;x-amz-date";
        let canonical = format!("{method}\n{path}\n{query}\n{headers}\n{signed}\n{payload}");
        let scope = format!("{day}/{}/s3/aws4_request", self.region);
        let to_sign = format!("AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}", hex(digest::digest(&digest::SHA256, canonical.as_bytes()).as_ref()));
        let mut k = sign(format!("AWS4{}", self.s.key.trim()).as_bytes(), day.as_bytes());
        for part in [self.region.as_str(), "s3", "aws4_request"] {
            k = sign(&k, part.as_bytes());
        }
        let signature = hex(&sign(&k, to_sign.as_bytes()));
        let auth = format!("AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed}, Signature={signature}", self.s.key_id.trim());

        let size = (body.len() as u64).max(expect);
        let timeout = Duration::from_secs(BASE_SECS + size / SLOWEST_BYTES_PER_SEC);
        let url = self.url(object, query);
        let result = match method {
            "PUT" => self
                .agent
                .put(&url)
                .config()
                .timeout_global(Some(timeout))
                .build()
                .header("Authorization", &auth)
                .header("x-amz-date", &amz_date)
                .header("x-amz-content-sha256", &payload)
                .header("Content-Type", "application/octet-stream")
                .send(body),
            "HEAD" => self
                .agent
                .head(&url)
                .config()
                .timeout_global(Some(timeout))
                .build()
                .header("Authorization", &auth)
                .header("x-amz-date", &amz_date)
                .header("x-amz-content-sha256", &payload)
                .call(),
            _ => self
                .agent
                .get(&url)
                .config()
                .timeout_global(Some(timeout))
                .build()
                .header("Authorization", &auth)
                .header("x-amz-date", &amz_date)
                .header("x-amz-content-sha256", &payload)
                .call(),
        };
        let resp = result.map_err(|e| match e {
            ureq::Error::Timeout(_) => "the upload took too long (the internet connection may be slow or down)".to_string(),
            ureq::Error::Io(_) | ureq::Error::BodyStalled => "the internet connection dropped".to_string(),
            ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => "the file storage couldn't be reached (check the internet connection)".to_string(),
            e => format!("the file storage couldn't be reached: {e}"),
        })?;
        let status = resp.status().as_u16();
        let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        let version = header("x-amz-version-id").unwrap_or_default();
        let date = header("date").and_then(|d| super::github::parse_http_date(&d));
        let body = if method == "HEAD" {
            Vec::new()
        } else {
            resp.into_body().with_config().limit(MAX_OBJECT).read_to_vec().map_err(|_| "the internet connection dropped while downloading".to_string())?
        };
        Ok(Answer { status, version, date, body })
    }

    /// Store `bytes` as `object`; its version id (the bucket keeps every version).
    pub fn put(&self, object: &str, bytes: &[u8]) -> Res<String> {
        let a = self.send("PUT", object, "", bytes, 0)?;
        if a.status >= 300 {
            return Err(error_of(a.status, &a.body));
        }
        Ok(a.version)
    }

    /// The bytes of `object` (a given version of it, or the newest); `size`: about how big it is.
    pub fn get(&self, object: &str, version: Option<&str>, size: u64) -> Res<Vec<u8>> {
        let query = version.filter(|v| !v.is_empty()).map(|v| format!("versionId={}", encode(v))).unwrap_or_default();
        let a = self.send("GET", object, &query, &[], size)?;
        if a.status >= 300 {
            return Err(error_of(a.status, &a.body));
        }
        Ok(a.body)
    }

    /// Whether `object` is stored.
    pub fn exists(&self, object: &str) -> Res<bool> {
        let a = self.send("HEAD", object, "", &[], 0)?;
        match a.status {
            s if s < 300 => Ok(true),
            404 => Ok(false),
            s => Err(error_of(s, &a.body)),
        }
    }

    /// Check the key reaches the bucket.
    pub fn check(&self) -> Res<()> {
        self.exists("lumen-check").map(|_| ())
    }
}

fn error_of(status: u16, body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let field = |tag: &str| text.split(&format!("<{tag}>")).nth(1).and_then(|s| s.split(&format!("</{tag}>")).next()).map(str::to_string);
    match (status, field("Code")) {
        (401 | 403, Some(c)) if c == "InvalidAccessKeyId" || c == "SignatureDoesNotMatch" => {
            "the team's file storage key isn't accepted (ask for a fresh team code)".into()
        }
        (401 | 403, _) => "the team's file storage refused this (its key may have been changed: ask for a fresh team code)".into(),
        (_, Some(c)) if c == "StorageCapExceeded" || c == "TransactionCapExceeded" || c == "DownloadCapExceeded" => {
            "the team's file storage is full for now (its free allowance is used up)".into()
        }
        (s, Some(c)) => format!("the file storage said {s} {c}{}", field("Message").map(|m| format!(": {m}")).unwrap_or_default()),
        (s, None) => format!("the file storage said {s}"),
    }
}

fn sign(key: &[u8], data: &[u8]) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), data).as_ref().to_vec()
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Percent-encode for a URL and its signature (RFC 3986 unreserved kept).
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// [`encode`] each `/`-separated part of an object name.
fn encode_key(s: &str) -> String {
    s.split('/').map(encode).collect::<Vec<_>>().join("/")
}

fn now_secs(skew: i64) -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) + skew
}

/// `20261222T073040Z` and `20261222` for `secs` since 1970 (UTC).
fn amz_dates(secs: i64) -> (String, String) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let day = format!("{y:04}{m:02}{d:02}");
    (format!("{day}T{:02}{:02}{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60), day)
}

/// The calendar date of a day number (days since 1970-01-01).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(amz_dates(0), ("19700101T000000Z".to_string(), "19700101".to_string()));
        // 2026-12-22 07:30:40 UTC
        assert_eq!(amz_dates(1_797_924_640).0, "20261222T073040Z");
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }

    /// The signing example from the AWS documentation (GET /test.txt, "examplebucket").
    #[test]
    fn signature_matches_aws_example() {
        let key = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
        let mut k = sign(format!("AWS4{key}").as_bytes(), b"20130524");
        for part in ["us-east-1", "s3", "aws4_request"] {
            k = sign(&k, part.as_bytes());
        }
        let canonical = "GET\n/test.txt\n\nhost:examplebucket.s3.amazonaws.com\nrange:bytes=0-9\nx-amz-content-sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855\nx-amz-date:20130524T000000Z\n\nhost;range;x-amz-content-sha256;x-amz-date\ne3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let to_sign = format!(
            "AWS4-HMAC-SHA256\n20130524T000000Z\n20130524/us-east-1/s3/aws4_request\n{}",
            hex(digest::digest(&digest::SHA256, canonical.as_bytes()).as_ref())
        );
        assert_eq!(hex(&sign(&k, to_sign.as_bytes())), "f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41");
    }

    #[test]
    fn names_are_encoded() {
        assert_eq!(encode_key("images/ab12"), "images/ab12");
        assert_eq!(encode("a b+c"), "a%20b%2Bc");
    }
}
