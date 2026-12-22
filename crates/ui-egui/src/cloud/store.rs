//! Where a cloud file's bytes go. With the team's file storage set up, a `.lumen` is split:
//!
//! - each image (`images/<key>` in the file: a content hash, or the svg importer's own key) goes
//!   to the bucket as `images/<sha256 of its bytes>`, named by its content: it never changes, is
//!   sent once, and is shared by every file and version using it;
//! - the rest (the design, its thumbnail and version history, small next to the images) stays on
//!   GitHub as before, a `.lumen` without its images plus a [`CLOUD_PART`] listing them. GitHub
//!   keeps every version of it compactly (it stores what changed), which a bucket wouldn't.
//!   A design part too big for GitHub (over [`GITHUB_MAX`]) goes to the bucket too, under its own
//!   content hash, and GitHub keeps a small [`Pointer`] to it.
//!
//! Nothing in the bucket is ever overwritten, so two saves can't mix up, and Lumen's key (which
//! can't delete) never needs to.
//!
//! Without the storage (an older team code) files go to GitHub whole, as before. A file GitHub
//! still holds whole opens as is and is split at its next save. Older Lumens open a split file
//! without its images; a pointer they can't open at all.

use std::collections::HashSet;
use std::io::{Cursor, Read as _, Write as _};
use std::path::PathBuf;
use std::sync::Mutex;

use ring::digest;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipArchive, ZipWriter};

use super::b2::{B2, Storage, hex};
use super::github::Res;

/// How many images go up or come down at once.
const PARALLEL: usize = 6;
/// The local copy of downloaded images is trimmed to this size (oldest first).
const CACHE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// The part of a split file listing its images (`{"images": [{"n": key, "h": sha256, "s": size}, …]}`).
pub const CLOUD_PART: &str = "cloud-images.json";
/// A design part bigger than this goes to the bucket (GitHub takes files up to 100 MB, sent
/// base64-encoded).
const GITHUB_MAX: usize = 40 * 1024 * 1024;

/// What GitHub holds for a design part kept in the bucket.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pointer {
    /// Marks the pointer (a `.lumen` is a zip, or a bare `document.json` without this field).
    #[serde(rename = "lumen-cloud")]
    pub format: u32,
    /// `files/<sha256>.lumen`.
    pub object: String,
    /// SHA-256 of the stored bytes, checked when they come back.
    pub sha256: String,
    pub size: u64,
}

#[derive(Default, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct ImageList {
    images: Vec<ImageRef>,
}

/// One image of a split file: its name in the file, the bucket's name for it, its size.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct ImageRef {
    #[serde(rename = "n")]
    name: String,
    #[serde(rename = "h")]
    sha256: String,
    #[serde(rename = "s")]
    size: u64,
}

/// An image taken out of a file: its reference and bytes.
type Image = (ImageRef, Vec<u8>);

pub struct Store {
    b2: Option<B2>,
    /// Downloaded images kept on this computer (`<settings>/cloud-images/<hash>`).
    cache: Option<PathBuf>,
    /// Images known to be in the bucket already (asked or sent this session).
    known: Mutex<HashSet<String>>,
    /// A design part bigger than this goes to the bucket ([`GITHUB_MAX`]).
    github_max: usize,
}

impl Store {
    pub fn new(storage: Option<&Storage>, cache: Option<PathBuf>) -> Self {
        let b2 = storage.filter(|s| s.ready()).map(B2::new);
        if let Some(dir) = cache.clone() {
            std::thread::Builder::new().name("lumen-cache-trim".into()).spawn(move || trim_cache(&dir, CACHE_BYTES)).ok();
        }
        Self { b2, cache, known: Mutex::new(HashSet::new()), github_max: GITHUB_MAX }
    }

    /// The bytes to give GitHub for the file `full` (a `.lumen`): its design part, once its images
    /// are in the bucket (or a pointer, for a design part too big for GitHub); `full` itself
    /// without the storage.
    pub fn pack(&self, full: Vec<u8>) -> Res<Vec<u8>> {
        let Some(b2) = &self.b2 else { return Ok(full) };
        let (light, images) = split(&full)?;
        drop(full);
        self.send_images(b2, images)?;
        if light.len() <= self.github_max {
            return Ok(light);
        }
        let sha256 = hex(digest::digest(&digest::SHA256, &light).as_ref());
        let object = format!("files/{sha256}.lumen");
        if !b2.exists(&object)? {
            b2.put(&object, &light)?;
        }
        serde_json::to_vec(&Pointer { format: 1, object, sha256, size: light.len() as u64 }).map_err(|e| e.to_string())
    }

    /// The `.lumen` for what GitHub holds (`raw`): put together with its images from the bucket
    /// for a split file, else `raw` itself.
    pub fn unpack(&self, raw: Vec<u8>) -> Res<Vec<u8>> {
        let needs = || "this file keeps its images in the team's file storage, which this copy of Lumen isn't set up for: install the latest Lumen".to_string();
        let light = match pointer(&raw) {
            Some(p) => {
                let b2 = self.b2.as_ref().ok_or_else(needs)?;
                let light = b2.get(&p.object, None, p.size)?;
                if hex(digest::digest(&digest::SHA256, &light).as_ref()) != p.sha256 {
                    return Err("the file came back damaged from the file storage; try again".into());
                }
                light
            }
            None => raw,
        };
        let Some(list) = image_list(&light) else { return Ok(light) };
        let b2 = self.b2.as_ref().ok_or_else(needs)?;
        let images = self.fetch_images(b2, &list.images)?;
        join(&light, images)
    }

    /// Store the images the bucket doesn't have yet, a few at a time.
    fn send_images(&self, b2: &B2, images: Vec<Image>) -> Res<()> {
        let todo: Vec<(String, Vec<u8>)> = {
            let known = self.known.lock().unwrap_or_else(|e| e.into_inner());
            let mut seen = HashSet::new();
            images.into_iter().filter(|(r, _)| !known.contains(&r.sha256) && seen.insert(r.sha256.clone())).map(|(r, b)| (r.sha256, b)).collect()
        };
        if todo.is_empty() {
            return Ok(());
        }
        let queue = Mutex::new(todo);
        let failed: Mutex<Option<String>> = Mutex::new(None);
        std::thread::scope(|s| {
            for _ in 0..PARALLEL {
                s.spawn(|| {
                    loop {
                        if failed.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
                            return;
                        }
                        let Some((hash, bytes)) = queue.lock().unwrap_or_else(|e| e.into_inner()).pop() else { return };
                        let object = format!("images/{hash}");
                        let r = b2.exists(&object).and_then(|there| if there { Ok(()) } else { b2.put(&object, &bytes).map(|_| ()) });
                        match r {
                            Ok(()) => {
                                self.known.lock().unwrap_or_else(|e| e.into_inner()).insert(hash.clone());
                                self.keep(&hash, &bytes);
                            }
                            Err(e) => *failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(e),
                        }
                    }
                });
            }
        });
        match failed.into_inner().unwrap_or_else(|e| e.into_inner()) {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// The images `wanted` (from this computer's copy when it has them), a few at a time.
    fn fetch_images(&self, b2: &B2, wanted: &[ImageRef]) -> Res<Vec<Image>> {
        let queue = Mutex::new(wanted.to_vec());
        let got = Mutex::new(Vec::with_capacity(wanted.len()));
        let failed: Mutex<Option<String>> = Mutex::new(None);
        std::thread::scope(|s| {
            for _ in 0..PARALLEL {
                s.spawn(|| {
                    loop {
                        if failed.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
                            return;
                        }
                        let Some(r) = queue.lock().unwrap_or_else(|e| e.into_inner()).pop() else { return };
                        let (hash, size) = (r.sha256.clone(), r.size);
                        let result = match self.cached(&hash) {
                            Some(b) => Ok(b),
                            None => b2.get(&format!("images/{hash}"), None, size).and_then(|b| {
                                if lumen_format::image_hash(&b) == hash {
                                    self.keep(&hash, &b);
                                    Ok(b)
                                } else {
                                    Err("an image came back damaged from the file storage; try again".to_string())
                                }
                            }),
                        };
                        match result {
                            Ok(b) => {
                                self.known.lock().unwrap_or_else(|e| e.into_inner()).insert(hash);
                                got.lock().unwrap_or_else(|e| e.into_inner()).push((r, b));
                            }
                            Err(e) => *failed.lock().unwrap_or_else(|e| e.into_inner()) = Some(e),
                        }
                    }
                });
            }
        });
        match failed.into_inner().unwrap_or_else(|e| e.into_inner()) {
            Some(e) => Err(e),
            None => Ok(got.into_inner().unwrap_or_else(|e| e.into_inner())),
        }
    }

    /// This computer's copy of image `hash`, when it has a sound one.
    fn cached(&self, hash: &str) -> Option<Vec<u8>> {
        let path = self.cache.as_ref()?.join(hash);
        let b = std::fs::read(&path).ok()?;
        if lumen_format::image_hash(&b) == hash {
            // Used now: trimmed last.
            let _ = std::fs::File::options().append(true).open(&path).and_then(|f| f.set_modified(std::time::SystemTime::now()));
            Some(b)
        } else {
            let _ = std::fs::remove_file(path);
            None
        }
    }

    /// Keep a copy of image `hash` on this computer (best effort).
    fn keep(&self, hash: &str, bytes: &[u8]) {
        let Some(dir) = &self.cache else { return };
        let path = dir.join(hash);
        if path.exists() || std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let tmp = dir.join(format!("{hash}.part"));
        if std::fs::File::create(&tmp).and_then(|mut f| f.write_all(bytes)).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// The images a split file lists (`None`: not a split file).
fn image_list(light: &[u8]) -> Option<ImageList> {
    let mut ar = ZipArchive::new(Cursor::new(light)).ok()?;
    let mut text = Vec::new();
    ar.by_name(CLOUD_PART).ok()?.read_to_end(&mut text).ok()?;
    serde_json::from_slice(&text).ok()
}

/// The pointer in `raw`, if it is one.
pub fn pointer(raw: &[u8]) -> Option<Pointer> {
    if raw.first() != Some(&b'{') || raw.len() > 16 * 1024 * 1024 {
        return None;
    }
    serde_json::from_slice::<Pointer>(raw).ok()
}

fn zip_err(e: impl std::fmt::Display) -> String {
    format!("the file couldn't be read as a Lumen file: {e}")
}

/// A name an image can have in a file (see `ImageData::is_valid_key`).
fn is_key(s: &str) -> bool {
    (1..=128).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `full` (a `.lumen`) as the file without its images, and the images.
fn split(full: &[u8]) -> Res<(Vec<u8>, Vec<Image>)> {
    let mut ar = ZipArchive::new(Cursor::new(full)).map_err(zip_err)?;
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    let mut images = Vec::new();
    for i in 0..ar.len() {
        let name = ar.name_for_index(i).ok_or_else(|| zip_err("a part is missing"))?.map_err(zip_err)?.into_owned();
        if name == CLOUD_PART {
            continue;
        }
        if let Some(key) = name.strip_prefix("images/").filter(|k| is_key(k)) {
            let mut bytes = Vec::new();
            ar.by_index(i).map_err(zip_err)?.read_to_end(&mut bytes).map_err(zip_err)?;
            let r = ImageRef { name: key.to_string(), sha256: lumen_format::image_hash(&bytes), size: bytes.len() as u64 };
            images.push((r, bytes));
            continue;
        }
        let entry = ar.by_index_raw(i).map_err(zip_err)?;
        w.raw_copy_file(entry).map_err(zip_err)?;
    }
    let list = ImageList { images: images.iter().map(|(r, _)| r.clone()).collect() };
    w.start_file(CLOUD_PART, SimpleFileOptions::default().compression_method(CompressionMethod::Deflated).last_modified_time(DateTime::default()))
        .map_err(zip_err)?;
    w.write_all(&serde_json::to_vec(&list).map_err(|e| e.to_string())?).map_err(zip_err)?;
    let light = w.finish().map_err(zip_err)?.into_inner();
    Ok((light, images))
}

/// The `.lumen` again from [`split`]'s parts.
fn join(light: &[u8], images: Vec<Image>) -> Res<Vec<u8>> {
    let mut ar = ZipArchive::new(Cursor::new(light)).map_err(zip_err)?;
    let total = light.len() + images.iter().map(|(_, b)| b.len() + 128).sum::<usize>();
    let mut w = ZipWriter::new(Cursor::new(Vec::with_capacity(total)));
    let mut names = HashSet::new();
    for i in 0..ar.len() {
        let entry = ar.by_index_raw(i).map_err(zip_err)?;
        let name = entry.name().map_err(zip_err)?.into_owned();
        if name == CLOUD_PART {
            continue;
        }
        names.insert(name);
        w.raw_copy_file(entry).map_err(zip_err)?;
    }
    // Images are already compressed: stored as they are.
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored).last_modified_time(DateTime::default()).large_file(true);
    for (r, bytes) in images {
        let name = format!("images/{}", r.name);
        if names.insert(name.clone()) {
            w.start_file(name, opts).map_err(zip_err)?;
            w.write_all(&bytes).map_err(zip_err)?;
        }
    }
    Ok(w.finish().map_err(zip_err)?.into_inner())
}

/// Delete the least recently used images in `dir` until it holds at most `limit` bytes.
fn trim_cache(dir: &std::path::Path, limit: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort_by_key(|f| f.0);
    for (_, len, path) in files {
        if total <= limit {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lumen_with_image() -> (Vec<u8>, String) {
        let mut doc = lumen_doc::Document::new("test");
        let png = {
            let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 10, 10, 255]));
            let mut out = Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let (hash, ..) = lumen_format::add_image(&mut doc, png).unwrap();
        (lumen_format::save_bytes(&doc, Some(b"thumb")).unwrap(), hash)
    }

    #[test]
    fn split_and_join_round_trip() {
        let (full, hash) = lumen_with_image();
        let (light, images) = split(&full).unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0.name, hash);
        assert_eq!(images[0].0.sha256, hash);
        assert!(light.len() < full.len());
        // The light file holds no image, and lists the one it uses.
        let mut ar = ZipArchive::new(Cursor::new(&light[..])).unwrap();
        assert!((0..ar.len()).all(|i| !ar.by_index(i).unwrap().name().unwrap().starts_with("images/")));
        assert_eq!(image_list(&light).unwrap().images, vec![images[0].0.clone()]);
        // It still opens (without the image) in a Lumen that doesn't know about the storage.
        assert!(lumen_format::load_bytes(&light).is_ok());
        let back = join(&light, images).unwrap();
        assert!(image_list(&back).is_none());
        let (a, _) = lumen_format::load_bytes(&full).unwrap();
        let (b, _) = lumen_format::load_bytes(&back).unwrap();
        assert_eq!(lumen_format::to_json(&a).unwrap(), lumen_format::to_json(&b).unwrap());
        assert_eq!(a.images.len(), b.images.len());
        let (_, again) = split(&back).unwrap();
        assert_eq!(again[0].0.name, hash);
    }

    /// The svg importer names images by its own key, not their content: they go too.
    #[test]
    fn images_not_named_by_content_go_too() {
        let full = lumen_format::zip_files([("document.json", &br#"{"format":"lumen","version":1}"#[..]), ("images/0123456789abcdef0123456789abcdef", &b"pixels"[..])]).unwrap();
        let (light, images) = split(&full).unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].0.name, "0123456789abcdef0123456789abcdef");
        assert_eq!(images[0].0.sha256, lumen_format::image_hash(b"pixels"));
        let back = join(&light, images).unwrap();
        let mut ar = ZipArchive::new(Cursor::new(&back[..])).unwrap();
        let mut b = Vec::new();
        ar.by_name("images/0123456789abcdef0123456789abcdef").unwrap().read_to_end(&mut b).unwrap();
        assert_eq!(b, b"pixels");
    }

    #[test]
    fn pointers_are_told_from_files() {
        let p = Pointer { format: 1, object: "files/k.lumen".into(), sha256: "s".into(), size: 3 };
        let raw = serde_json::to_vec(&p).unwrap();
        assert_eq!(pointer(&raw), Some(p));
        let (full, _) = lumen_with_image();
        assert_eq!(pointer(&full), None);
        assert_eq!(pointer(br#"{"format":"lumen","version":1}"#), None);
    }

    #[test]
    fn without_storage_files_pass_through() {
        let s = Store::new(None, None);
        let (full, _) = lumen_with_image();
        assert_eq!(s.pack(full.clone()).unwrap(), full);
        assert_eq!(s.unpack(full.clone()).unwrap(), full);
        let p = Pointer { format: 1, object: "files/k.lumen".into(), sha256: "s".into(), size: 3 };
        assert!(s.unpack(serde_json::to_vec(&p).unwrap()).is_err());
        // A split file needs the storage for its images.
        let (light, _) = split(&full).unwrap();
        assert!(s.unpack(light).is_err());
    }

    /// Against the real bucket: `LUMEN_B2_KEYS` names a file with `endpoint=`, `bucket=`,
    /// `key_id=` and `application_key=` lines. Run with `--ignored`. Leaves two small objects.
    #[test]
    #[ignore]
    fn real_bucket_round_trip() {
        let text = std::fs::read_to_string(std::env::var("LUMEN_B2_KEYS").expect("LUMEN_B2_KEYS")).unwrap();
        let field = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(&format!("{k}="))).unwrap().trim().to_string();
        let storage = Storage { endpoint: field("endpoint"), bucket: field("bucket"), key_id: field("key_id"), key: field("application_key") };
        B2::new(&storage).check().unwrap();
        // A new image each run, so the upload really happens.
        let mut doc = lumen_doc::Document::new("bucket test");
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let png = {
            let img = image::RgbaImage::from_fn(8, 8, |x, y| image::Rgba([(stamp >> (x * 3)) as u8, (stamp >> (y * 5)) as u8, x as u8 * 30, 255]));
            let mut out = Cursor::new(Vec::new());
            image::DynamicImage::ImageRgba8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        let (hash, ..) = lumen_format::add_image(&mut doc, png).unwrap();
        let full = lumen_format::save_bytes(&doc, None).unwrap();

        let cache = std::env::temp_dir().join(format!("lumen-bucket-test-{stamp}"));
        let sender = Store::new(Some(&storage), Some(cache.join("a")));
        let light = sender.pack(full.clone()).unwrap();
        assert!(pointer(&light).is_none() && image_list(&light).is_some());
        assert!(B2::new(&storage).exists(&format!("images/{hash}")).unwrap());

        // Another computer: nothing cached, everything from the bucket.
        let reader = Store::new(Some(&storage), Some(cache.join("b")));
        let back = reader.unpack(light).unwrap();
        let (a, _) = lumen_format::load_bytes(&full).unwrap();
        let (b, _) = lumen_format::load_bytes(&back).unwrap();
        assert_eq!(lumen_format::to_json(&a).unwrap(), lumen_format::to_json(&b).unwrap());
        assert!(cache.join("b").join(&hash).exists());

        // A design part too big for GitHub: stored in the bucket, GitHub gets a pointer.
        let mut big = Store::new(Some(&storage), None);
        big.github_max = 0;
        let raw = big.pack(full.clone()).unwrap();
        let p = pointer(&raw).unwrap();
        assert!(p.object.starts_with("files/"));
        let back = reader.unpack(raw).unwrap();
        assert_eq!(lumen_format::to_json(&lumen_format::load_bytes(&back).unwrap().0).unwrap(), lumen_format::to_json(&a).unwrap());
        let _ = std::fs::remove_dir_all(&cache);
    }

    #[test]
    fn cache_trims_oldest() {
        let dir = std::env::temp_dir().join(format!("lumen-cache-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, name) in ["a", "b", "c"].iter().enumerate() {
            let p = dir.join(name);
            std::fs::write(&p, [0u8; 100]).unwrap();
            let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000 + i as u64);
            std::fs::File::options().append(true).open(&p).unwrap().set_modified(t).unwrap();
        }
        trim_cache(&dir, 150);
        assert!(!dir.join("a").exists() && !dir.join("b").exists() && dir.join("c").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
