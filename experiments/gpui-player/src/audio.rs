use neri_playback::{
    analyzer::SharedAudioLevel,
    player::{PlayerEngine, wait_for_seek_result},
};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

// Audio callbacks advance in blocks. Run the UI at display cadence, correcting
// drift gradually, but never extrapolate past the last submitted audio block.
#[derive(Default)]
struct VisualClock {
    previous: Option<Instant>,
    raw: f64,
    shown: f64,
}

impl VisualClock {
    fn sample(&mut self, now: Instant, raw: f64, playing: bool, speed: f64) -> f32 {
        let dt = self
            .previous
            .replace(now)
            .map(|prev| now.duration_since(prev).as_secs_f64() * speed);
        if let Some(dt) = dt.filter(|_| playing && raw >= self.raw && raw - self.raw < 0.25) {
            // Keep a small cushion for the next callback. Avoid snapping back
            // on every block boundary or moving forward during a stall.
            let error = raw - self.shown - 0.08;
            self.shown = (self.shown + dt * (1. + (error * 2.).clamp(-0.08, 0.08))).min(raw);
        } else {
            self.shown = raw;
        }
        self.raw = raw;
        self.shown as f32
    }
}

use neri_playback::queue::PlayQueue;

// The decoder may still be playing a song removed from the editable queue.
#[derive(Clone)]
pub struct SessionQueue {
    pub list: PlayQueue,
    pub heartbeat: Option<Heartbeat>,
    detached: Option<neri_model::TrackInfo>,
}
#[derive(Clone, Default)]
pub struct Heartbeat {
    pub epoch: u64,
    pub inserted: std::collections::HashSet<String>,
    pub pinned: std::collections::HashSet<String>,
    pub request: std::sync::Arc<()>,
    pub failures: u8,
    pub searching: bool,
}
impl From<PlayQueue> for SessionQueue {
    fn from(list: PlayQueue) -> Self {
        Self {
            list,
            heartbeat: None,
            detached: None,
        }
    }
}
impl std::ops::Deref for SessionQueue {
    type Target = PlayQueue;
    fn deref(&self) -> &PlayQueue {
        &self.list
    }
}
impl std::ops::DerefMut for SessionQueue {
    fn deref_mut(&mut self) -> &mut PlayQueue {
        &mut self.list
    }
}
impl SessionQueue {
    pub fn current(&self) -> Option<&neri_model::TrackInfo> {
        self.detached.as_ref().or_else(|| self.list.current())
    }
    pub fn detached(&self) -> bool {
        self.detached.is_some()
    }
    pub fn clear_upcoming(&mut self) {
        self.heartbeat = None;
        self.detached = self.current().cloned();
        let mut empty = PlayQueue::new();
        empty.repeat_mode = self.list.repeat_mode;
        empty.shuffle = self.list.shuffle;
        self.list = empty;
    }
    pub fn remove_selected(&mut self, index: usize) {
        self.forget(index);
        self.detached = self.current().cloned();
        self.list.current_index = Some(if index + 1 < self.list.tracks.len() {
            index + 1
        } else {
            index - 1
        });
        self.list.remove_inactive(index);
    }
    fn forget(&mut self, index: usize) {
        if let (Some(h), Some(t)) = (&mut self.heartbeat, self.list.tracks.get(index)) {
            h.inserted.remove(&t.url);
            h.pinned.remove(&t.url);
        }
    }
    pub fn remove_inactive(&mut self, index: usize) {
        if self.list.current_index != Some(index) {
            self.forget(index);
        }
        self.list.remove_inactive(index);
    }
    pub fn enqueue_group(&mut self, tracks: Vec<neri_model::TrackInfo>, next: bool) {
        if let Some(h) = &mut self.heartbeat {
            for t in &tracks {
                h.inserted.remove(&t.url);
                if next {
                    h.pinned.insert(t.url.clone());
                }
            }
        }
        self.list.enqueue_group(tracks, next)
    }
    pub fn insert_heartbeat(&mut self, batch: Vec<neri_model::TrackInfo>) -> usize {
        let (Some(h), Some(i)) = (&mut self.heartbeat, self.list.current_index) else {
            return 0;
        };
        if self.list.shuffle || self.detached.is_some() || i >= self.list.tracks.len() {
            return 0;
        }
        let mut seen = std::collections::HashSet::new();
        let mut at = i + 1;
        for (j, t) in self.list.tracks.iter().enumerate() {
            seen.insert(t.url.clone());
            if j >= at && (h.inserted.contains(&t.url) || (j == at && h.pinned.contains(&t.url))) {
                at = j + 1;
            }
        }
        let added: Vec<_> = batch
            .into_iter()
            .filter(|t| seen.insert(t.url.clone()))
            .take(30)
            .collect();
        let n = added.len();
        h.inserted.extend(added.iter().map(|t| t.url.clone()));
        self.list.tracks.splice(at..at, added);
        n
    }
    pub fn stop_heartbeat(&mut self) {
        let Some(h) = self.heartbeat.take() else {
            return;
        };
        for i in (0..self.list.tracks.len()).rev() {
            if self.list.current_index != Some(i) && h.inserted.contains(&self.list.tracks[i].url) {
                self.list.remove_inactive(i);
            }
        }
    }
}

pub struct Audio {
    pub engine: PlayerEngine,
    pub queue: SessionQueue,
    pub lyrics: crate::local::Lyrics,
    pub cover: Option<crate::artwork::Cover>,
    pub cover_request: Option<std::sync::Arc<()>>,
    last_query: Instant,
    pending: Option<(u64, u64, Receiver<bool>)>,
    pub peak: f32,
    visual: VisualClock,
    pub raw: f32,
    pub ended: bool,
    pub stalled: Option<u64>,
    pub stall_pending: bool,
    pub recovered: Option<Instant>,
    pub managed: bool,
    pub lan_seek: Option<tokio::sync::mpsc::Sender<u64>>,
    pub fade: Option<(std::sync::Arc<()>, bool)>,
    // Keep range reads and prefetch alive for the lifetime of the decoder.
    runtime: Option<tokio::runtime::Runtime>,
}

impl Audio {
    pub fn streaming(&self) -> bool {
        self.runtime.is_some()
    }

    pub fn stream(url: String) -> Result<Self, Box<dyn std::error::Error>> {
        Self::open_stream(url, String::new(), 0, 0.15)
    }
    pub fn open_stream(
        url: String,
        referer: String,
        duration: u64,
        volume: f32,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let client = crate::shell::http()
            .connect_timeout(Duration::from_secs(8))
            .build()?;
        Self::open_with_client(client, url, referer, duration, volume, 0)
    }
    pub fn open_with_client(
        client: reqwest::Client,
        url: String,
        referer: String,
        duration: u64,
        volume: f32,
        position: u64,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        use neri_playback::remote::RemoteAudioSource;
        use std::sync::{Arc, atomic::AtomicU64};
        let started = Instant::now();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let generation = Arc::new(AtomicU64::new(0));
        let reader = runtime.block_on(RemoteAudioSource::open(
            client,
            url,
            referer,
            None,
            duration,
            generation.clone(),
            0,
        ))?;
        eprintln!(
            "HTTP open_ms={} bytes={}",
            started.elapsed().as_millis(),
            reader.byte_len()
        );
        let mut engine = PlayerEngine::with_playback_generation(generation);
        engine.set_volume(volume);
        engine.play_remote_at(reader, duration, position, 0)?;
        eprintln!(
            "HTTP ready_ms={} duration_ms={}",
            started.elapsed().as_millis(),
            engine.duration_ms
        );
        Ok(Self::new(
            engine,
            neri_playback::queue::PlayQueue::new(),
            crate::local::Lyrics::from_lines(Vec::new()),
            None,
            Some(runtime),
        ))
    }

    pub fn open(paths: Vec<std::path::PathBuf>, lyric_id: Option<u64>) -> Self {
        let paths: Vec<_> = paths
            .into_iter()
            .map(|p| std::path::absolute(&p).unwrap_or(p))
            .collect();
        let (tracks, skipped) = neri_library::library::scanner::read_audio_files(&paths, None);
        for skip in skipped {
            eprintln!("skipped {}: {}", skip.path, skip.reason);
        }
        Self::local(tracks, 0, lyric_id, 0.15).expect("open local track")
    }

    pub fn local(
        tracks: Vec<neri_model::TrackInfo>,
        index: usize,
        lyric_id: Option<u64>,
        volume: f32,
    ) -> Result<Self, String> {
        let mut queue = neri_playback::queue::PlayQueue::new();
        queue.set_tracks(tracks, index);
        let first = queue.current().ok_or("没有可播放的文件")?;
        let lyrics = lyric_id
            .and_then(|id| {
                crate::local::Lyrics::matched(
                    id,
                    &first.title,
                    &first.artist,
                    &first.album,
                    first.duration_ms,
                )
            })
            .unwrap_or_else(|| crate::local::Lyrics::new(&first.url));
        let cover = crate::artwork::local(first.cover_url.as_deref());
        let mut engine = PlayerEngine::new();
        engine.set_volume(volume);
        engine.play_file(&first.url, 0).map_err(|e| e.to_string())?;
        eprintln!("neri-playback duration_ms={}", engine.duration_ms);
        let audio = Self::new(engine, queue, lyrics, cover, None);
        audio.report();
        Ok(audio)
    }

    fn new(
        engine: PlayerEngine,
        queue: neri_playback::queue::PlayQueue,
        lyrics: crate::local::Lyrics,
        cover: Option<crate::artwork::Cover>,
        runtime: Option<tokio::runtime::Runtime>,
    ) -> Self {
        Self {
            runtime,
            engine,
            queue: queue.into(),
            lyrics,
            cover,
            cover_request: None,
            last_query: Instant::now(),
            pending: None,
            peak: 0.,
            visual: VisualClock::default(),
            raw: 0.,
            managed: false,
            lan_seek: None,
            fade: None,
            ended: false,
            stalled: None,
            stall_pending: false,
            recovered: None,
        }
    }

    fn report(&self) {
        let t = self.queue.current().unwrap();
        eprintln!(
            "track {}/{} title={:?} artist={:?} album={:?} cover={} lines={}",
            self.queue.current_index.unwrap() + 1,
            self.queue.tracks.len(),
            t.title,
            t.artist,
            t.album,
            self.cover.is_some(),
            self.lyrics.lines.len()
        );
    }

    pub fn advance(&mut self, forward: bool) {
        let previous = self.queue.current_index;
        let Some(track) = (if forward {
            self.queue.next()
        } else {
            self.queue.prev()
        }) else {
            return;
        };
        if let Err(err) = self.engine.play_file(&track.url, 0) {
            self.queue.current_index = previous;
            eprintln!("change track: {err}");
            return;
        }
        self.pending = None;
        self.visual = VisualClock::default();
        self.last_query = Instant::now();
        self.lyrics = crate::local::Lyrics::new(&track.url);
        self.cover = crate::artwork::local(track.cover_url.as_deref());
        self.report();
    }

    pub fn toggle(&mut self) {
        if self.engine.is_playing {
            self.engine.pause();
        } else if self.engine.ended_transition().is_some() {
            self.seek(0);
        } else {
            self.engine.resume();
        }
    }

    pub fn seek(&mut self, ms: u64) {
        if let Some(tx) = &self.lan_seek {
            let _ = tx.try_send(ms);
            return;
        }
        self.seek_local(ms)
    }
    pub fn seek_local(&mut self, ms: u64) {
        self.stalled = None;
        self.stall_pending = false;
        match self.engine.request_seek(ms, 0) {
            Ok(request) => {
                std::thread::spawn(move || {
                    if let Err(err) = wait_for_seek_result(&request) {
                        eprintln!("seek: {err}");
                    }
                });
            }
            Err(err) => eprintln!("seek: {err}"),
        }
    }

    pub fn tick(&mut self) -> f32 {
        self.engine.take_output_removed_pause();
        if let Some((transition, generation, rx)) = self.pending.take() {
            match rx.try_recv() {
                Ok(true)
                    if self.engine.is_playing
                        && transition == self.engine.transition_generation()
                        && Some(generation) == self.engine.loaded_generation() =>
                {
                    let pos = self.engine.position_ms();
                    if self.managed
                        && self.streaming()
                        && self.lan_seek.is_none()
                        && (self.engine.lost_output_session(Some(generation))
                            || premature_eof(pos, self.engine.duration_ms))
                    {
                        self.stalled = Some(pos);
                        self.stall_pending = true;
                        self.engine.pause();
                    } else {
                        self.engine.mark_ended(transition);
                        if self.managed {
                            self.ended = true;
                        } else {
                            self.advance(true);
                        }
                    }
                }
                Err(TryRecvError::Empty) => self.pending = Some((transition, generation, rx)),
                _ => {}
            }
        }
        if self.pending.is_none() && self.last_query.elapsed() >= Duration::from_millis(200) {
            self.last_query = Instant::now();
            self.pending = self.engine.begin_finished_query().and_then(|rx| {
                Some((
                    self.engine.transition_generation(),
                    self.engine.loaded_generation()?,
                    rx,
                ))
            });
        }
        if let Some(signal) = SharedAudioLevel::try_snapshot(&self.engine.shared_audio_level) {
            self.peak = self.peak.max(signal.0);
            *gpui_renderer_wgpu::NERI_AUDIO.lock().unwrap() = signal;
        }
        let raw = self.engine.position_ms() as f64 / 1000.;
        self.raw = raw as f32;
        self.visual.sample(
            Instant::now(),
            raw,
            self.engine.is_playing,
            self.engine.speed as f64,
        )
    }
}

// Same end tolerance as the Tauri playback ticker, including unknown-length streams.
fn premature_eof(position: u64, duration: u64) -> bool {
    duration != 0
        && position.saturating_add(5000) < duration
        && position.saturating_mul(100) / duration < 98
}

#[cfg(test)]
mod recovery_tests {
    use super::premature_eof;

    #[test]
    fn only_restart_known_streams_outside_both_end_tolerances() {
        assert!(!premature_eof(10_000, 0));
        assert!(!premature_eof(0, 4_000));
        assert!(premature_eof(94_999, 100_000));
        assert!(!premature_eof(95_000, 100_000));
        assert!(premature_eof(979_999, 1_000_000));
        assert!(!premature_eof(980_000, 1_000_000));
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.engine.stop();
    }
}
