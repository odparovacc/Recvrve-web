//! The browser's stand-in for `std::fs`: the app's files (config, themes, autosaves,
//! counter data) live in memory and are kept in the browser's IndexedDB, so they survive
//! reloads. The functions here mirror the `std::fs` ones the app uses, so the rest of the
//! code reads and writes files as it did on the desktop.
//!
//! [`USER_DIR`] stands for the user's own disk: a file picked in an open dialog is placed
//! there (see `dialog.rs`), and a file written there is handed to the browser as a
//! download. Its files stay in memory only.
//!
//! Every path is absolute (a relative one is taken from `/`), with `/` between names.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use wasm_bindgen::prelude::*;

/// The user's own files: uploads arrive here, and writes here become downloads.
pub const USER_DIR: &str = "/files";
/// Not kept across reloads.
const EPHEMERAL: [&str; 2] = [USER_DIR, "/tmp"];

#[wasm_bindgen(inline_js = r#"
let dbp = null;
function db() {
  if (!dbp) {
    dbp = new Promise((resolve, reject) => {
      const r = indexedDB.open("recvrve", 1);
      r.onupgradeneeded = () => r.result.createObjectStore("files");
      r.onsuccess = () => resolve(r.result);
      r.onerror = () => reject(r.error);
    });
  }
  return dbp;
}
export async function vfs_load() {
  try {
    if (navigator.storage && navigator.storage.persist) navigator.storage.persist().catch(() => {});
    const d = await db();
    return await new Promise((resolve, reject) => {
      const out = [];
      const req = d.transaction("files", "readonly").objectStore("files").openCursor();
      req.onsuccess = () => {
        const c = req.result;
        if (c) { out.push([c.key, c.value.d ?? null, c.value.m ?? 0]); c.continue(); }
        else resolve(out);
      };
      req.onerror = () => reject(req.error);
    });
  } catch (e) {
    console.warn("Recvrve: the browser's storage is not available, nothing will be kept", e);
    return [];
  }
}
function run(f) {
  db().then((d) => f(d.transaction("files", "readwrite").objectStore("files")))
    .catch((e) => console.warn("Recvrve: storage write failed", e));
}
export function vfs_put(key, data, m) { run((s) => s.put({ d: data, m }, key)); }
export function vfs_del(key) { run((s) => s.delete(key)); }
export function vfs_del_tree(key) {
  run((s) => { s.delete(key); s.delete(IDBKeyRange.bound(key + "/", key + "/￿")); });
}
"#)]
extern "C" {
    fn vfs_load() -> js_sys::Promise;
    fn vfs_put(key: &str, data: JsValue, modified: f64);
    fn vfs_del(key: &str);
    fn vfs_del_tree(key: &str);
}

struct FileData {
    bytes: Vec<u8>,
    /// Milliseconds since 1970.
    modified: f64,
}

#[derive(Default)]
struct Fs {
    files: BTreeMap<String, FileData>,
    dirs: BTreeSet<String>,
}

thread_local! {
    static FS: RefCell<Fs> = RefCell::new(Fs::default());
    /// Object URLs handed out for files (see [`object_url`]), with the version they show.
    static URLS: RefCell<HashMap<String, (f64, String)>> = RefCell::new(HashMap::new());
}

fn now_ms() -> f64 {
    js_sys::Date::now()
}

/// `path` as the key it is stored under: `/a/b`, without `.`, `..` or a trailing `/`.
fn key(path: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in path.components() {
        match c {
            Component::Normal(n) => parts.push(n.to_string_lossy().into_owned()),
            Component::ParentDir => {
                parts.pop();
            }
            _ => {}
        }
    }
    format!("/{}", parts.join("/"))
}

fn parent_key(key: &str) -> Option<&str> {
    if key == "/" {
        return None;
    }
    Some(match key.rfind('/') {
        Some(0) | None => "/",
        Some(i) => &key[..i],
    })
}

fn persisted(key: &str) -> bool {
    !EPHEMERAL
        .iter()
        .any(|d| key == *d || key.starts_with(&format!("{d}/")))
}

fn not_found(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("{} not found", path.display()),
    )
}

impl Fs {
    fn is_dir(&self, key: &str) -> bool {
        key == "/" || self.dirs.contains(key)
    }

    /// Records `key` and its parents as folders.
    fn add_dirs(&mut self, key: &str) {
        let mut k = Some(key);
        while let Some(d) = k {
            if d == "/" || !self.dirs.insert(d.to_string()) {
                break;
            }
            if persisted(d) {
                vfs_put(d, JsValue::NULL, 0.0);
            }
            k = parent_key(d);
        }
    }

    fn put(&mut self, key: String, bytes: Vec<u8>) {
        if let Some(parent) = parent_key(&key) {
            let parent = parent.to_string();
            self.add_dirs(&parent);
        }
        let modified = now_ms();
        if persisted(&key) {
            vfs_put(&key, js_sys::Uint8Array::from(&bytes[..]).into(), modified);
        } else if is_download(&key) {
            crate::web::download(&key[USER_DIR.len() + 1..], &bytes);
        }
        self.files.insert(key, FileData { bytes, modified });
    }
}

/// A finished file written straight into [`USER_DIR`]: the browser downloads it.
fn is_download(key: &str) -> bool {
    key.strip_prefix(USER_DIR)
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|name| {
            !name.contains('/')
                && ![".tmp", ".part", ".bak"]
                    .iter()
                    .any(|ext| name.ends_with(ext))
        })
}

/// Loads the files kept by the browser. Called once, before the app starts.
pub async fn init() {
    let Ok(list) = wasm_bindgen_futures::JsFuture::from(vfs_load()).await else {
        return;
    };
    let list: js_sys::Array = list.unchecked_into();
    FS.with_borrow_mut(|fs| {
        for item in list.iter() {
            let item: js_sys::Array = item.unchecked_into();
            let Some(key) = item.get(0).as_string() else {
                continue;
            };
            let data = item.get(1);
            if data.is_null() || data.is_undefined() {
                fs.dirs.insert(key);
            } else {
                let bytes = js_sys::Uint8Array::new(&data).to_vec();
                let modified = item.get(2).as_f64().unwrap_or(0.0);
                fs.files.insert(key, FileData { bytes, modified });
            }
        }
        // Folders of files whose folder entry went missing.
        let parents: Vec<String> = fs
            .files
            .keys()
            .filter_map(|k| parent_key(k).map(str::to_string))
            .collect();
        for p in parents {
            let mut k = Some(p.as_str());
            while let Some(d) = k {
                if d == "/" {
                    break;
                }
                fs.dirs.insert(d.to_string());
                k = parent_key(d);
            }
        }
    });
}

/// Puts a file into memory without downloading it (an uploaded file).
pub fn insert_upload(path: &Path, bytes: Vec<u8>) {
    let key = key(path);
    FS.with_borrow_mut(|fs| {
        if let Some(parent) = parent_key(&key) {
            let parent = parent.to_string();
            fs.add_dirs(&parent);
        }
        fs.files.insert(
            key,
            FileData {
                bytes,
                modified: now_ms(),
            },
        );
    });
}

// ---- The `std::fs` functions ----

pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    FS.with_borrow(|fs| {
        fs.files
            .get(&key(path))
            .map(|f| f.bytes.clone())
            .ok_or_else(|| not_found(path))
    })
}

pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn write(path: impl AsRef<Path>, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let path = path.as_ref();
    let k = key(path);
    FS.with_borrow_mut(|fs| {
        if fs.is_dir(&k) {
            return Err(io::Error::new(
                io::ErrorKind::IsADirectory,
                format!("{} is a folder", path.display()),
            ));
        }
        fs.put(k, contents.as_ref().to_vec());
        Ok(())
    })
}

pub fn create_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    let k = key(path.as_ref());
    FS.with_borrow_mut(|fs| {
        if fs.files.contains_key(&k) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{k} is a file"),
            ));
        }
        fs.add_dirs(&k);
        Ok(())
    })
}

pub fn create_dir(path: impl AsRef<Path>) -> io::Result<()> {
    let k = key(path.as_ref());
    FS.with_borrow_mut(|fs| {
        if fs.files.contains_key(&k) || fs.is_dir(&k) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("{k} already exists"),
            ));
        }
        if !parent_key(&k).is_some_and(|p| fs.is_dir(p)) {
            return Err(not_found(path.as_ref()));
        }
        fs.add_dirs(&k);
        Ok(())
    })
}

pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
    let bytes = read(from)?;
    let len = bytes.len() as u64;
    write(to, bytes)?;
    Ok(len)
}

pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (from.as_ref(), to.as_ref());
    let (kf, kt) = (key(from), key(to));
    let data = FS.with_borrow_mut(|fs| fs.files.remove(&kf));
    let Some(data) = data else {
        return Err(not_found(from));
    };
    if persisted(&kf) {
        vfs_del(&kf);
    }
    FS.with_borrow_mut(|fs| fs.put(kt, data.bytes));
    Ok(())
}

pub fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    let k = key(path);
    let removed = FS.with_borrow_mut(|fs| fs.files.remove(&k));
    if removed.is_none() {
        return Err(not_found(path));
    }
    if persisted(&k) {
        vfs_del(&k);
    }
    Ok(())
}

pub fn remove_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    let k = key(path);
    let prefix = format!("{}/", k.trim_end_matches('/'));
    let found = FS.with_borrow_mut(|fs| {
        if !fs.dirs.contains(&k) {
            return false;
        }
        fs.dirs.retain(|d| *d != k && !d.starts_with(&prefix));
        fs.files.retain(|f, _| !f.starts_with(&prefix));
        true
    });
    if !found {
        return Err(not_found(path));
    }
    if persisted(&k) {
        vfs_del_tree(&k);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct FileType {
    dir: bool,
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.dir
    }
    pub fn is_file(&self) -> bool {
        !self.dir
    }
}

#[derive(Clone, Debug)]
pub struct Metadata {
    dir: bool,
    len: u64,
    modified: f64,
}

impl Metadata {
    pub fn is_dir(&self) -> bool {
        self.dir
    }
    pub fn is_file(&self) -> bool {
        !self.dir
    }
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn file_type(&self) -> FileType {
        FileType { dir: self.dir }
    }
    pub fn modified(&self) -> io::Result<SystemTime> {
        Ok(UNIX_EPOCH + Duration::from_micros((self.modified * 1000.0) as u64))
    }
}

pub fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    let path = path.as_ref();
    let k = key(path);
    FS.with_borrow(|fs| {
        if let Some(f) = fs.files.get(&k) {
            Ok(Metadata {
                dir: false,
                len: f.bytes.len() as u64,
                modified: f.modified,
            })
        } else if fs.is_dir(&k) {
            Ok(Metadata {
                dir: true,
                len: 0,
                modified: 0.0,
            })
        } else {
            Err(not_found(path))
        }
    })
}

pub struct DirEntry {
    path: PathBuf,
    meta: Metadata,
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }
    pub fn file_name(&self) -> OsString {
        self.path.file_name().unwrap_or_default().to_os_string()
    }
    pub fn file_type(&self) -> io::Result<FileType> {
        Ok(self.meta.file_type())
    }
    pub fn metadata(&self) -> io::Result<Metadata> {
        Ok(self.meta.clone())
    }
}

pub type ReadDir = std::vec::IntoIter<io::Result<DirEntry>>;

/// The files and folders directly inside `path`, by name.
pub fn read_dir(path: impl AsRef<Path>) -> io::Result<ReadDir> {
    let path = path.as_ref();
    let k = key(path);
    let prefix = if k == "/" { "/".to_string() } else { format!("{k}/") };
    let direct = |p: &&String| p.starts_with(&prefix) && !p[prefix.len()..].contains('/');
    FS.with_borrow(|fs| {
        if !fs.is_dir(&k) {
            return Err(not_found(path));
        }
        let mut entries: Vec<io::Result<DirEntry>> = Vec::new();
        for d in fs.dirs.iter().filter(direct) {
            entries.push(Ok(DirEntry {
                path: path.join(&d[prefix.len()..]),
                meta: Metadata {
                    dir: true,
                    len: 0,
                    modified: 0.0,
                },
            }));
        }
        for (f, data) in fs.files.iter().filter(|(f, _)| direct(f)) {
            entries.push(Ok(DirEntry {
                path: path.join(&f[prefix.len()..]),
                meta: Metadata {
                    dir: false,
                    len: data.bytes.len() as u64,
                    modified: data.modified,
                },
            }));
        }
        Ok(entries.into_iter())
    })
}

// ---- `Path` methods, which on the web can't see these files ----

pub fn is_file(path: impl AsRef<Path>) -> bool {
    let k = key(path.as_ref());
    FS.with_borrow(|fs| fs.files.contains_key(&k))
}

pub fn is_dir(path: impl AsRef<Path>) -> bool {
    let k = key(path.as_ref());
    FS.with_borrow(|fs| fs.is_dir(&k))
}

pub fn exists(path: impl AsRef<Path>) -> bool {
    let k = key(path.as_ref());
    FS.with_borrow(|fs| fs.files.contains_key(&k) || fs.is_dir(&k))
}

/// An object URL showing the file at `path`, for `<img>` and CSS. The same URL is handed
/// out until the file changes.
pub fn object_url(path: &Path, mime: &str) -> Option<String> {
    let k = key(path);
    let modified = FS.with_borrow(|fs| fs.files.get(&k).map(|f| f.modified))?;
    if let Some(url) = URLS.with_borrow(|u| {
        u.get(&k)
            .filter(|(m, _)| *m == modified)
            .map(|(_, url)| url.clone())
    }) {
        return Some(url);
    }
    let bytes = read(path).ok()?;
    let url = crate::web::blob_url(&bytes, mime)?;
    if let Some((_, old)) = URLS.with_borrow_mut(|u| u.insert(k, (modified, url.clone()))) {
        let _ = web_sys::Url::revoke_object_url(&old);
    }
    Some(url)
}
