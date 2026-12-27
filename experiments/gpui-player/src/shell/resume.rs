use super::*;
use neri_playback::queue::PlayQueue;

// Persist queue metadata, never decoder URLs, cookies, or server credentials.
#[derive(Serialize, Deserialize)]
struct Snapshot {
    tracks: Vec<TrackInfo>,
    index: usize,
    position: u64,
    repeat: RepeatMode,
    shuffle: bool,
    #[serde(default)]
    order: Vec<usize>,
}
pub(super) struct Session {
    path: Option<PathBuf>,
    pending: Option<Snapshot>,
    last: Option<(bool, u64, RepeatMode, bool)>,
}
impl Session {
    pub(super) fn load(smoke: bool) -> Self {
        let path = if smoke {
            None
        } else {
            state_file().map(|p| p.with_file_name("queue.json"))
        };
        let pending = path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice::<Snapshot>(&b).ok())
            .filter(|v| v.index < v.tracks.len());
        Self {
            path,
            pending,
            last: None,
        }
    }
    pub(super) fn available(&self) -> bool {
        self.pending.is_some()
    }
    pub(super) fn label(&self) -> Option<String> {
        let v = self.pending.as_ref()?;
        Some(format!(
            "继续播放 · {} · {} / {} 首 · {}",
            v.tracks[v.index].title,
            v.index + 1,
            v.tracks.len(),
            time(v.position)
        ))
    }
    pub(super) fn changed(&mut self) {
        self.last = None;
        self.pending = None;
    }
    pub(super) fn clear(&mut self) {
        self.changed();
        if let Some(p) = &self.path {
            let _ = std::fs::remove_file(p);
        }
    }
}
impl Player {
    pub(super) fn restore(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.shell.as_ref().and_then(|s| s.resume.pending.as_ref()) else {
            return;
        };
        let mut q = PlayQueue::new();
        q.repeat_mode = v.repeat;
        q.shuffle = v.shuffle;
        q.set_tracks(v.tracks.clone(), v.index);
        q.restore_shuffle_sequence(&v.order);
        let duration = v.tracks[v.index].duration_ms;
        let ms = if duration > 0 && v.position.saturating_add(750) >= duration {
            0
        } else {
            v.position
        };
        self.open_at(q, false, ms, cx);
    }
    pub(crate) fn checkpoint(&mut self, force: bool) {
        let (Some(s), Some(a)) = (&mut self.shell, &self.audio) else {
            return;
        };
        if s.lan.active() {
            return;
        }
        if force {
            s.flush_meter(false, false)
        }
        let Some(path) = &s.resume.path else { return };
        let Some(index) = a.queue.current_index else {
            return;
        };
        let position = a.engine.position_ms();
        let stamp = (
            a.engine.is_playing,
            position,
            a.queue.repeat_mode,
            a.queue.shuffle,
        );
        if !force
            && s.resume.last.is_some_and(|(playing, ms, r, shuffle)| {
                playing == stamp.0
                    && position.abs_diff(ms) < if playing { 10000 } else { 1 }
                    && r == stamp.2
                    && shuffle == stamp.3
            })
        {
            return;
        }
        s.resume.last = Some(stamp);
        let snapshot = Snapshot {
            tracks: a.queue.tracks.clone(),
            index,
            position,
            repeat: stamp.2,
            shuffle: stamp.3,
            order: a.queue.shuffle_sequence().to_vec(),
        };
        let result = (|| -> std::io::Result<()> {
            let dir = path.parent().unwrap();
            std::fs::create_dir_all(dir)?;
            let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer(&mut tmp, &snapshot)?;
            tmp.persist(path)?;
            Ok(())
        })();
        if result.is_err() {
            s.status = "无法保存播放队列".into();
        }
    }
}
