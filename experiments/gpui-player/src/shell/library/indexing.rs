use super::*;
use neri_library::library::scanner::{
    IndexedTrack, ScanSkipped, is_audio_path, is_image_path, read_audio_files,
    scan_directory_indexed,
};
use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Instant, SystemTime},
};

const SETTLE: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub(super) struct Indexing {
    folders: Arc<HashMap<PathBuf, Folder>>,
    watching: Option<async_channel::Sender<()>>,
    additions: Vec<PathBuf>,
    forget: Option<PathBuf>,
    dirty: bool,
    covers_changed: bool,
    pub(super) watch_failed: bool,
}

#[derive(Default)]
struct Folder {
    entries: HashMap<String, IndexedTrack>,
    device: Option<u64>,
}

impl Folder {
    fn append_to(&self, snapshot: &mut Snapshot, cancel: &AtomicBool) -> Option<()> {
        for entry in self.entries.values() {
            if cancel.load(Relaxed) {
                return None;
            }
            if let Ok(ms) = u64::try_from(entry.stamp.modified_ms)
                && let Some(time) = SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(ms))
            {
                snapshot.modified.insert(entry.track.url.clone(), time);
            }
            snapshot.tracks.push(entry.track.clone());
        }
        Some(())
    }
}

fn device(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        path.metadata().ok().map(|m| m.dev())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

struct Monitor {
    watcher: Option<RecommendedWatcher>,
    changes: async_channel::Receiver<()>,
    covers: Arc<AtomicBool>,
    failed: bool,
}

fn relevant(event: &Event, covers: &AtomicBool) -> bool {
    use notify::event::{CreateKind, ModifyKind, RemoveKind};
    if matches!(event.kind, EventKind::Access(_)) {
        return false;
    }
    let directory = matches!(
        event.kind,
        EventKind::Create(CreateKind::Folder | CreateKind::Any)
            | EventKind::Remove(RemoveKind::Folder | RemoveKind::Any)
            | EventKind::Modify(ModifyKind::Name(_))
    );
    let mut changed = event.need_rescan();
    if changed {
        covers.store(true, Relaxed);
    }
    for path in &event.paths {
        if path.components().any(|part| part.as_os_str() == ".tmp") {
            continue;
        }
        if is_image_path(path) {
            covers.store(true, Relaxed);
            changed = true;
        } else if directory || is_audio_path(path) || path.extension().is_none() {
            changed = true;
        }
    }
    changed
}

impl Monitor {
    fn start(dirs: &[PathBuf], cancel: &AtomicBool) -> Self {
        let (tx, changes) = async_channel::bounded(1);
        let covers = Arc::new(AtomicBool::new(false));
        let images = covers.clone();
        let mut watcher = RecommendedWatcher::new(
            move |event: notify::Result<Event>| {
                if event.is_ok_and(|event| relevant(&event, &images)) {
                    let _ = tx.try_send(());
                }
            },
            Config::default().with_follow_symlinks(false),
        )
        .ok();
        let mut failed = watcher.is_none();
        if let Some(w) = &mut watcher {
            for dir in dirs {
                if cancel.load(Relaxed) {
                    break;
                }
                failed |= w.watch(dir, RecursiveMode::Recursive).is_err();
            }
        }
        Self {
            watcher,
            changes,
            covers,
            failed,
        }
    }

    fn install(self, index: &mut Indexing, cx: &mut Context<Player>) {
        let Self {
            watcher,
            changes,
            covers,
            failed,
        } = self;
        index.watch_failed = failed;
        let (stop, stopped) = async_channel::bounded(1);
        index.watching = Some(stop);
        // Dropping a native watcher can join an OS thread. Keep that off the UI thread.
        cx.background_executor()
            .spawn(async move {
                let _ = stopped.recv().await;
                drop(watcher);
            })
            .detach();
        cx.spawn(async move |this, cx| {
            while changes.recv().await.is_ok() {
                loop {
                    cx.background_executor().timer(SETTLE).await;
                    if changes.try_recv().is_err() {
                        break;
                    }
                }
                if changes.is_closed() {
                    break;
                }
                let images = covers.swap(false, Relaxed);
                if this
                    .update(cx, |player, cx| {
                        let Some(s) = player.shell.as_mut() else {
                            return;
                        };
                        let index = &mut s.catalog.indexing;
                        index.covers_changed |= images;
                        if s.loading {
                            index.dirty = true;
                        } else {
                            s.start_scan(vec![], true, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
}

#[derive(Default)]
struct Snapshot {
    additions: Vec<PathBuf>,
    folders: HashMap<PathBuf, Folder>,
    counts: HashMap<PathBuf, Option<usize>>,
    tracks: Vec<TrackInfo>,
    modified: HashMap<String, SystemTime>,
    skipped: (usize, Vec<ScanSkipped>),
    metadata: HashMap<PathBuf, (u64, SystemTime)>,
    monitor: Option<Monitor>,
}

impl Snapshot {
    fn skip(&mut self, errors: Vec<ScanSkipped>) {
        self.skipped.0 += errors.len();
        self.skipped
            .1
            .extend(errors.into_iter().take(100 - self.skipped.1.len()));
    }
}

struct Job {
    roots: Vec<PathBuf>,
    additions: Vec<PathBuf>,
    downloads: Vec<PathBuf>,
    previous: Arc<HashMap<PathBuf, Folder>>,
    cancel: Arc<AtomicBool>,
    progress: Arc<Mutex<String>>,
    reuse: bool,
    watch: bool,
}

impl Job {
    fn check(&self) -> Option<()> {
        (!self.cancel.load(Relaxed)).then_some(())
    }

    fn run(mut self) -> Option<Snapshot> {
        let mut out = Snapshot::default();
        for path in std::mem::take(&mut self.additions) {
            self.check()?;
            if let Ok(path) = path.canonicalize()
                && !self.roots.contains(&path)
            {
                self.roots.push(path.clone());
                out.additions.push(path);
            }
        }
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        for path in &self.roots {
            self.check()?;
            if path.is_dir()
                || self.previous.contains_key(path)
                || (!is_audio_path(path) && !path.is_file())
            {
                dirs.push(path.clone());
            } else {
                files.push(path.clone());
            }
        }
        // Register before walking so a change during the scan survives the handoff.
        if self.watch && !dirs.is_empty() {
            out.monitor = Some(Monitor::start(&dirs, &self.cancel));
        }
        for chunk in self.downloads.chunks(16) {
            self.check()?;
            out.metadata.extend(downloads::metadata(chunk.to_vec()));
            files.extend(chunk.iter().filter(|p| p.is_file()).cloned());
        }
        for chunk in files.chunks(8) {
            self.check()?;
            let (items, bad) = read_audio_files(chunk, None);
            for track in &items {
                self.check()?;
                if let Ok(time) = std::fs::metadata(&track.url).and_then(|m| m.modified()) {
                    out.modified.insert(track.url.clone(), time);
                }
            }
            out.tracks.extend(items);
            out.skip(bad);
            *self.progress.lock().unwrap() = format!(
                "已读取 {} 首 · 跳过 {} 项\n{}",
                out.tracks.len(),
                out.skipped.0,
                chunk.last()?.display()
            );
        }
        let mut visited = files.len();
        for dir in dirs {
            self.check()?;
            let old = self.previous.get(&dir);
            // Full rescans must still supply the unreadable-subtree fallback. A negative
            // stamp cannot match FileStamp::of, so accessible files get fresh tags.
            let mut invalidated = HashMap::new();
            let previous = match old {
                Some(folder) if self.reuse => &folder.entries,
                Some(folder) => {
                    for (key, entry) in &folder.entries {
                        self.check()?;
                        let mut entry = entry.clone();
                        entry.stamp.modified_ms = -1;
                        invalidated.insert(key.clone(), entry);
                    }
                    &invalidated
                }
                None => &invalidated,
            };
            let mut entries = 0;
            let current = device(&dir);
            let result = scan_directory_indexed(
                &dir.to_string_lossy(),
                None,
                &self.cancel,
                previous,
                |n, found, bad, path| {
                    entries = n;
                    *self.progress.lock().unwrap() = format!(
                        "已检查 {} 项 · 已读取 {} 首 · 跳过 {} 项\n{}",
                        visited + n,
                        out.tracks.len() + found,
                        out.skipped.0 + bad,
                        path.display()
                    );
                },
            );
            self.check()?;
            visited += entries;
            let disconnected = old.is_some_and(|f| f.device.is_some() && f.device != current);
            match result {
                Ok(scan) if !disconnected || !scan.entries.is_empty() => {
                    out.skip(scan.skipped);
                    out.counts.insert(dir.clone(), Some(scan.entries.len()));
                    let mut folder = Folder {
                        device: current,
                        ..Default::default()
                    };
                    for entry in scan.entries {
                        self.check()?;
                        folder.entries.insert(entry.track.url.clone(), entry);
                    }
                    folder.append_to(&mut out, &self.cancel)?;
                    out.folders.insert(dir, folder);
                }
                failure => {
                    out.skip(vec![ScanSkipped {
                        path: dir.display().to_string(),
                        reason: failure
                            .err()
                            .map_or_else(|| "挂载点已断开".into(), |e| e.to_string()),
                    }]);
                    out.counts.insert(dir.clone(), None);
                    let folder = Folder {
                        entries: old.map(|f| f.entries.clone()).unwrap_or_default(),
                        device: old.and_then(|f| f.device),
                    };
                    folder.append_to(&mut out, &self.cancel)?;
                    out.folders.insert(dir, folder);
                }
            }
        }
        self.check()?;
        let mut seen = HashSet::new();
        out.tracks.retain(|t| seen.insert(t.url.clone()));
        out.tracks
            .sort_by_cached_key(|t| (t.title.to_lowercase(), t.url.clone()));
        self.check()?;
        Some(out)
    }
}

impl Shell {
    pub(super) fn forget_folder(&mut self, i: usize, cx: &mut Context<Player>) {
        // Only commit the source-list edit together with the replacement snapshot.
        self.catalog.indexing.forget = Some(self.state.roots[i].clone());
        self.scan(vec![], cx);
    }

    pub(in crate::shell) fn scan(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Player>) {
        self.start_scan(paths, false, cx);
    }

    fn start_scan(&mut self, paths: Vec<PathBuf>, automatic: bool, cx: &mut Context<Player>) {
        let index = &mut self.catalog.indexing;
        if self.loading {
            index.additions.extend(paths);
            self.rescan = true;
            return;
        }
        if paths.is_empty() && self.state.roots.is_empty() && self.state.downloaded.is_empty() {
            *index = Indexing::default();
            self.skipped_files = Default::default();
            self.show_skipped = false;
            self.folders.clear();
            self.modified.clear();
            self.files.metadata.clear();
            self.tracks.clone_from(&self.state.remote);
            self.status.clear();
            return;
        }
        self.loading = true;
        self.scan_cancel = Default::default();
        self.scan_progress = Default::default();
        self.scan_started = Instant::now();
        let forget = index.forget.take();
        let mut roots = self.state.roots.clone();
        roots.retain(|path| Some(path) != forget.as_ref());
        let job = Job {
            roots,
            additions: paths,
            downloads: self.state.downloaded.clone(),
            previous: index.folders.clone(),
            cancel: self.scan_cancel.clone(),
            progress: self.scan_progress.clone(),
            reuse: !std::mem::take(&mut index.covers_changed) && automatic,
            watch: (!self.smoke || self.scan_fixture.is_some())
                && (!automatic || index.watching.is_none() || index.watch_failed),
        };
        let token = self.scan_cancel.clone();
        let replace_watch = job.watch;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut result = cx
                .background_executor()
                .spawn(async move { job.run() })
                .await;
            let _ = this.update(cx, |p, cx| {
                let Some(s) = p.shell.as_mut() else { return };
                if !Arc::ptr_eq(&token, &s.scan_cancel) {
                    return;
                }
                s.loading = false;
                let index = &mut s.catalog.indexing;
                let dirty = std::mem::take(&mut index.dirty);
                let next = std::mem::take(&mut index.additions);
                let queued = std::mem::take(&mut s.rescan);
                if !token.load(Relaxed)
                    && let Some(out) = result.take()
                {
                    if let Some(monitor) = out.monitor {
                        monitor.install(index, cx);
                    } else if replace_watch {
                        index.watching = None;
                        index.watch_failed = false;
                    }
                    let old = std::mem::replace(&mut index.folders, Arc::new(out.folders));
                    let tracks = std::mem::replace(&mut s.tracks, out.tracks);
                    cx.background_executor()
                        .spawn(async move {
                            drop((old, tracks));
                        })
                        .detach();
                    s.tracks.extend(s.state.remote.iter().cloned());
                    let mut changed = false;
                    if let Some(path) = forget
                        && let Some(i) = s.state.roots.iter().position(|root| root == &path)
                    {
                        s.state.roots.remove(i);
                        if let Some(count) = s.folders.remove(&path) {
                            s.catalog.scan.forget(i, path, count);
                        }
                        s.catalog.focus = None;
                        changed = true;
                    }
                    s.folders = out.counts;
                    s.modified = out.modified;
                    s.skipped_files = out.skipped;
                    s.show_skipped = false;
                    s.files.metadata = out.metadata;
                    s.update_chips();
                    if !automatic {
                        s.status.clear();
                    }
                    for path in out.additions {
                        if !s.state.roots.contains(&path) {
                            s.state.roots.push(path);
                            changed = true;
                        }
                    }
                    if changed {
                        s.save();
                    }
                    p.refresh();
                } else {
                    s.status = "已取消扫描".into();
                }
                let s = p.shell.as_mut().unwrap();
                if queued || (dirty && !token.load(Relaxed)) {
                    s.start_scan(next, !queued, cx);
                }
                cx.notify();
            });
            // Cancellation can race with a completed job, including a new OS watcher.
            if let Some(discarded) = result {
                cx.background_executor()
                    .spawn(async move {
                        drop(discarded);
                    })
                    .detach();
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Arc, AtomicBool, Duration, Folder, HashMap, Instant, Job, Monitor, Path, PathBuf, Relaxed,
    };

    fn job(root: &Path, previous: Arc<HashMap<PathBuf, Folder>>) -> Job {
        Job {
            roots: vec![root.to_owned()],
            additions: vec![],
            downloads: vec![],
            previous,
            cancel: Default::default(),
            progress: Default::default(),
            reuse: true,
            watch: false,
        }
    }

    #[test]
    fn cancelled_and_offline_scans_preserve_the_last_snapshot() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("album.v1");
        std::fs::create_dir(&root).unwrap();
        let song = root.join("song.aac");
        let silent = include_bytes!(
            "../../../../../src-tauri/crates/neri-playback/src/fixtures/hls-silence.aac"
        );
        std::fs::write(&song, silent).unwrap();
        let first = job(&root, Default::default()).run().unwrap();
        assert_eq!(first.tracks.len(), 1);
        let previous = Arc::new(first.folders);
        let cancelled = job(&root, previous.clone());
        cancelled.cancel.store(true, Relaxed);
        assert!(cancelled.run().is_none());
        let moved = tmp.path().join("offline");
        std::fs::rename(&root, &moved).unwrap();
        let offline = job(&root, previous).run().unwrap();
        assert_eq!(offline.counts[&root], None);
        assert_eq!(offline.tracks[0].url, first.tracks[0].url);
        assert_eq!(
            std::fs::read(moved.join("song.aac")).unwrap().as_slice(),
            silent
        );
        std::fs::create_dir(&root).unwrap();
        let empty = job(&root, Arc::new(offline.folders)).run().unwrap();
        assert_eq!(empty.counts[&root], Some(0));
        assert!(empty.tracks.is_empty());
    }

    #[test]
    fn watcher_reports_nested_audio_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let nested = tmp.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        let monitor = Monitor::start(&[tmp.path().to_owned()], &AtomicBool::new(false));
        assert!(!monitor.failed);
        std::fs::write(nested.join("track.flac"), []).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while monitor.changes.try_recv().is_err() {
            assert!(Instant::now() < deadline, "nested change not delivered");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
