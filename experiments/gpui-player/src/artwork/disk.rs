use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
};

static ROOT: RwLock<Option<(PathBuf, u64)>> = RwLock::new(None);
static WRITER: Mutex<()> = Mutex::new(());
static USED: AtomicU64 = AtomicU64::new(0);
pub fn usage() -> u64 {
    USED.load(Ordering::Relaxed)
}
pub fn configure(dir: Option<PathBuf>, limit: u64) {
    *ROOT.write().unwrap() = dir.map(|d| (d, limit));
    trim(limit)
}
pub fn key(url: &str) -> Option<PathBuf> {
    let root = ROOT.read().ok()?;
    let dir = &root.as_ref()?.0;
    Some(dir.join(format!("{:x}.cover", Sha256::digest(url.as_bytes()))))
}
pub fn save(path: &Path, data: &[u8]) {
    let Ok(_writer) = WRITER.lock() else { return };
    let Some((dir, limit)) = ROOT.read().unwrap().clone() else {
        return;
    };
    if path.parent() != Some(&dir)
        || fs::create_dir_all(&dir).is_err()
        || !dir.symlink_metadata().is_ok_and(|m| m.is_dir())
    {
        return;
    }
    if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(&dir)
        && tmp.write_all(data).is_ok()
        && tmp.persist_noclobber(path).is_ok()
    {
        let n = data.len() as u64;
        if USED.fetch_add(n, Ordering::Relaxed) + n > limit {
            prune(&dir, limit * 9 / 10)
        }
    }
}
pub fn trim(limit: u64) {
    let Some((dir, _)) = ROOT.read().unwrap().clone() else {
        USED.store(0, Ordering::Relaxed);
        return;
    };
    std::thread::spawn(move || {
        let Ok(_writer) = WRITER.lock() else { return };
        if let Some((current, budget)) = ROOT.read().unwrap().clone()
            && current == dir
        {
            prune(&dir, limit.min(budget))
        }
    });
}
pub(crate) fn cache_name(path: &Path) -> bool {
    path.extension().is_some_and(|x| x == "cover")
        && path
            .file_stem()
            .and_then(|x| x.to_str())
            .is_some_and(|x| x.len() == 64 && x.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn prune(dir: &Path, limit: u64) {
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        USED.store(0, Ordering::Relaxed);
        return;
    }
    let Ok(entries) = dir.read_dir() else { return };
    let mut files = Vec::new();
    let mut total = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        if cache_name(&path)
            && let Ok(m) = path.symlink_metadata()
            && m.is_file()
        {
            files.push((m.modified().ok(), m.len(), path));
            total += m.len();
        }
    }
    files.sort_unstable();
    for (_, n, path) in files {
        if total <= limit {
            break;
        }
        if fs::remove_file(path).is_ok() {
            total -= n
        }
    }
    USED.store(total, Ordering::Relaxed);
}
