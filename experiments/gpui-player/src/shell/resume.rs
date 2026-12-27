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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    heartbeat: Option<std::collections::HashSet<String>>,
    #[serde(default)]
    order: Vec<usize>,
    #[serde(default)]
    bookmarks: std::collections::BTreeMap<String, u64>,
}
pub(super) struct Session {
    bookmarks: std::collections::BTreeMap<String, u64>,
    path: Option<PathBuf>,
    pending: Option<Snapshot>,
    last: Option<(bool, u64, RepeatMode, bool)>,
}
impl Session {
    pub(super) fn restored_heartbeat(
        &self,
        queue: &PlayQueue,
        epoch: u64,
    ) -> Option<crate::audio::Heartbeat> {
        let saved = self.pending.as_ref()?;
        let keys = saved.heartbeat.as_ref()?;
        if queue.shuffle
            || queue.current_index != Some(saved.index)
            || !queue
                .tracks
                .iter()
                .map(|t| &t.url)
                .eq(saved.tracks.iter().map(|t| &t.url))
        {
            return None;
        }
        Some(crate::audio::Heartbeat {
            epoch,
            inserted: queue
                .tracks
                .iter()
                .filter(|t| t.source == neri_model::TrackSource::Netease && keys.contains(&t.url))
                .map(|t| t.url.clone())
                .collect(),
            ..Default::default()
        })
    }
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
            bookmarks: pending
                .as_ref()
                .map(|v| v.bookmarks.clone())
                .unwrap_or_default(),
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
        self.bookmarks.clear();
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
        let prefs = &self.shell.as_ref().unwrap().state.prefs;
        if !prefs.forget_mode {
            q.repeat_mode = v.repeat;
            q.shuffle = v.shuffle;
        }
        q.set_tracks(v.tracks.clone(), v.index);
        if !prefs.forget_mode {
            q.restore_shuffle_sequence(&v.order);
        }
        let duration = v.tracks[v.index].duration_ms;
        let ms = if prefs.forget_position
            || duration > 0 && v.position.saturating_add(750) >= duration
        {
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
        s.resume.remember(a, s.state.prefs.long_form);
        let Some(path) = &s.resume.path else { return };
        let snapshot = Snapshot {
            bookmarks: s.resume.bookmarks.clone(),
            tracks: a.queue.tracks.clone(),
            index,
            position: if s.state.prefs.forget_position || a.queue.detached() {
                0
            } else {
                position
            },
            repeat: if s.state.prefs.forget_mode {
                RepeatMode::Off
            } else {
                stamp.2
            },
            shuffle: !s.state.prefs.forget_mode && stamp.3,
            heartbeat: a
                .queue
                .heartbeat
                .as_ref()
                .filter(|_| !s.state.prefs.forget_mode && !stamp.3)
                .map(|h| h.inserted.clone()),
            order: if s.state.prefs.forget_mode {
                vec![]
            } else {
                a.queue.shuffle_sequence().to_vec()
            },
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
impl Session {
    fn key(t: &TrackInfo) -> String {
        format!(
            "{:?}:{}",
            t.source,
            if t.source == neri_model::TrackSource::Local {
                &t.url
            } else {
                &t.id
            }
        )
    }
    pub(super) fn bookmark(&self, t: &TrackInfo) -> u64 {
        self.bookmarks
            .get(&Self::key(t))
            .copied()
            .filter(|ms| ms.saturating_add(5000) < t.duration_ms)
            .unwrap_or(0)
    }
    pub(super) fn remember(&mut self, a: &Audio, enabled: bool) {
        if !enabled {
            self.bookmarks.clear();
            return;
        }
        let Some(t) = a.queue.current().filter(|t| t.duration_ms >= 600000) else {
            return;
        };
        let ms = a.engine.position_ms();
        let key = Self::key(t);
        if ms < 1000 || ms.saturating_add(5000) >= t.duration_ms {
            self.bookmarks.remove(&key);
        } else {
            self.bookmarks.insert(key, ms);
        }
    }
}
