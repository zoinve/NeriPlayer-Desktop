//! Opt-in Windows debug regression. Only the ordinary history writer may upload.
use super::*;
use neri_platform::api::netease::client::NeteaseClient;
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicUsize, Ordering},
};
#[allow(dead_code)]
#[path = "../../examples/netease-history.rs"]
mod fixture;

pub(super) fn picker_lists() -> (serde_json::Value, u64) {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let (api, uid) = fixture::login().await.expect("authenticated account");
        let data = api
            .get_user_playlists(uid)
            .await
            .ok()
            .expect("playlist metadata");
        (data, uid)
    })
}

pub(crate) fn check_hearts() {
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let (api, uid) = fixture::login().await.expect("authenticated account");
        cloud::Cloud::check_heart_metadata(&api, uid).await;
    });
}

pub(super) struct Run {
    pub(super) dir: PathBuf,
    pub(super) api: Arc<NeteaseClient>,
    pub(super) uid: u64,
    pub(super) id: u64,
    pub(super) cache: PathBuf,
    pub(super) next: Option<TrackInfo>,
    pub(super) port: Option<u16>,
    before: u64,
}
pub(super) static RUN: OnceLock<Run> = OnceLock::new();
static CLICK: AtomicUsize = AtomicUsize::new(0);
static CONFIRMED: AtomicUsize = AtomicUsize::new(0);
pub(super) static SENT: AtomicUsize = AtomicUsize::new(0);
static FAIL: AtomicUsize = AtomicUsize::new(0);
pub(super) fn fixture_url(port: u16, quality: &str, id: u64) -> String {
    let route = if FAIL.load(Ordering::SeqCst) == 1 {
        "offline"
    } else if id != RUN.get().unwrap().id {
        "next"
    } else {
        quality
    };
    let ext = if route == "standard" { "mp3" } else { "flac" };
    format!("http://127.0.0.1:{port}/{route}.{ext}")
}
pub(crate) fn prepare(path: Option<PathBuf>, port: Option<u16>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (api, uid) = rt.block_on(fixture::login()).unwrap();
    let (id, cache, before, next) = if let Some(path) = path {
        let (id, _, cache) = fixture::cached().unwrap();
        let before = rt.block_on(fixture::recent(&api, id)).unwrap();
        assert!(before > 0);
        let next =
            neri_library::library::scanner::read_audio_files(&[path.canonicalize().unwrap()], None)
                .0
                .pop()
                .unwrap();
        assert_eq!(next.source, neri_model::TrackSource::Local);
        (id, cache, before, Some(next))
    } else {
        assert!(port.is_some());
        let (id, _, cache) = fixture::cached().unwrap();
        (id, cache, 0, None)
    };
    RUN.set(Run {
        dir: dir.path().into(),
        api: Arc::new(api),
        uid,
        id,
        cache,
        next,
        port,
        before,
    })
    .ok()
    .unwrap();
    dir
}
#[link(name = "user32")]
unsafe extern "system" {
    fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
}
pub(super) fn control(d: Div, action: Action) -> Div {
    if RUN.get().is_none() {
        return d;
    }
    let code = match action {
        Action::Go(Page::Netease) => 1,
        Action::Load(cloud::Section::Recent) => 2,
        Action::PlayCloud(i) => 100 + i,
        Action::Toggle => 3,
        Action::Next(true) => 4,
        _ => return d,
    };
    d.relative().child(
        canvas(
            |_, _, _| (),
            move |b: Bounds<Pixels>, _, win, _| {
                if CLICK
                    .compare_exchange(code, 0, Ordering::SeqCst, Ordering::Relaxed)
                    .is_err()
                {
                    return;
                }
                let raw_window_handle::RawWindowHandle::Win32(h) =
                    raw_window_handle::HasWindowHandle::window_handle(win)
                        .unwrap()
                        .as_raw()
                else {
                    return;
                };
                let scale = win.scale_factor();
                let x = ((f32::from(b.origin.x) + f32::from(b.size.width) * 0.5) * scale).round()
                    as isize;
                let y = ((f32::from(b.origin.y) + f32::from(b.size.height) * 0.5) * scale).round()
                    as isize;
                println!("Win32 click {code} at {x},{y}");
                for (msg, key) in [(0x200, 0), (0x201, 1), (0x202, 0)] {
                    // Handle belongs to this rendered GPUI window; no global input injection.
                    assert_ne!(
                        unsafe { PostMessageW(h.hwnd.get(), msg, key, (y << 16) | x) },
                        0
                    );
                }
            },
        )
        .absolute()
        .inset_0()
        .size_full(),
    )
}
impl Player {
    pub(super) fn live_step(&mut self, t: f32, cx: &mut Context<Self>) {
        let run = RUN.get().unwrap();
        let s = self.shell.as_ref().unwrap();
        let a = self.audio.as_ref();
        let pos = a.map_or(0, |a| a.engine.position_ms());
        let playing = a.is_some_and(|a| a.engine.is_playing);
        let dt = t - self.previous.0;
        assert!(t < 110., "Windows test timed out phase {}", self.phase);
        let click = match self.phase {
            0 if t > 1. && !s.loading => {
                assert!(!s.state.sync_history);
                if run.port.is_none() {
                    self.act(Action::HistorySync, cx);
                }
                1
            }
            1 if s.page == Page::Netease && dt > 0.65 => {
                println!("PASS Windows NetEase navigation");
                2
            }
            2 if dt > 0.7 => {
                let tracks = s.cloud.tracks();
                if run.port.is_some() {
                    if tracks.len() < 2 {
                        return;
                    }
                    println!("PASS live recent full queue {} rows", tracks.len());
                    100 + tracks
                        .iter()
                        .position(|v| v.id == run.id.to_string())
                        .expect("cached track missing from recent")
                } else {
                    let Some(i) = tracks
                        .iter()
                        .position(|track| track.id == run.id.to_string())
                    else {
                        return;
                    };
                    println!("PASS authenticated recent list {} rows", tracks.len());
                    100 + i
                }
            }
            _ if run.port.is_some() && self.phase >= 3 => return self.stream_step(t, cx),
            3 if playing && pos > 2600 => {
                println!("PASS playback position={pos}ms elapsed={dt:.3}s");
                3
            }
            4 if !playing && dt > 0.35 => 0,
            5 if dt > 1.3 => {
                assert!(!playing && pos == self.previous.1 as u64);
                println!("PASS paused position={pos}ms stable for {dt:.3}s");
                3
            }
            6 if playing && pos > self.previous.1 as u64 + 400 => 0,
            7 if dt > 4. => {
                let elapsed = pos - self.previous.1 as u64;
                let underruns = neri_playback::player::start_gate::take_underruns();
                println!("resume PCM={elapsed}ms wall={dt:.3}s underruns={underruns}");
                assert!(playing && (elapsed as f32 - dt * 1000.).abs() < 250.);
                4
            }
            8 if a.is_some_and(|a| a.queue.current_index == Some(1)) && playing && pos > 150 => {
                println!("PASS next, local PCM={pos}ms");
                self.act(Action::Toggle, cx);
                std::thread::spawn(move || {
                    let rt = tokio::runtime::Runtime::new().unwrap();
                    for delay in [2, 4, 8, 15, 30] {
                        std::thread::sleep(Duration::from_secs(delay));
                        if let Ok(after) = rt.block_on(fixture::recent(&run.api, run.id))
                            && after > run.before
                        {
                            println!("PASS same song playTime {} -> {after}", run.before);
                            CONFIRMED.store(1, Ordering::SeqCst);
                            break;
                        }
                    }
                });
                0
            }
            9 if CONFIRMED.load(Ordering::SeqCst) == 1 && SENT.load(Ordering::SeqCst) == 1 => {
                println!("PASS Windows automatic scrobble once");
                cx.quit();
                0
            }
            _ => return,
        };
        self.phase += 1;
        self.previous = (t, pos as f32);
        CLICK.store(click, Ordering::SeqCst);
        cx.notify()
    }
    fn stream_step(&mut self, t: f32, cx: &mut Context<Self>) {
        let s = self.shell.as_ref().unwrap();
        assert!(!s.state.sync_history);
        if s.resolving {
            return;
        }
        let Some(a) = self.audio.as_ref() else {
            if t - self.previous.0 > 1. {
                panic!("stream start failed: {}", s.status)
            }
            return;
        };
        let pos = a.engine.position_ms();
        let index = a.queue.current_index.unwrap();
        assert!(a.streaming() && a.engine.is_playing);
        let tracks = s.cloud.tracks();
        let first = tracks
            .iter()
            .position(|v| v.id == RUN.get().unwrap().id.to_string())
            .unwrap();
        assert_eq!(a.queue.tracks.len(), tracks.len());
        assert_eq!(a.queue.current().unwrap().id, tracks[index].id);
        let click = match self.phase {
            3 if pos > 1200 && a.peak > 0. => {
                assert_eq!(index, first);
                println!("PASS HTTP PCM {pos}ms; injecting HTTP 503");
                FAIL.store(1, Ordering::SeqCst);
                self.act(Action::StreamLevel(3), cx);
                0
            }
            4 if pos > self.previous.1 as u64 + 250 => {
                assert_eq!(s.status, "音频流打开失败");
                assert_eq!(s.state.sound.quality(), "standard");
                assert_eq!(index, first);
                println!("PASS failed switch kept playing at {pos}ms, retrying");
                FAIL.store(0, Ordering::SeqCst);
                self.act(Action::StreamLevel(3), cx);
                0
            }
            5 if pos > self.previous.1 as u64 + 350 => {
                assert_eq!(s.state.sound.quality(), "lossless");
                assert_eq!(index, first);
                assert!(s.status.is_empty());
                assert!(
                    (pos as f32 - self.previous.1 - (t - self.previous.0) * 1000.).abs() < 500.
                );
                println!("PASS switch and recovery {} -> {pos}ms", self.previous.1);
                4
            }
            6 if index == first + 1 && pos > 500 && a.peak > 0. => {
                println!("PASS full queue next HTTP PCM {pos}ms");
                self.act(Action::Next(false), cx);
                0
            }
            7 if index == first && pos > 500 && a.peak > 0. => {
                assert_eq!(SENT.load(Ordering::SeqCst), 0);
                println!("PASS full queue previous HTTP PCM {pos}ms; history off");
                cx.quit();
                0
            }
            _ => return,
        };
        self.phase += 1;
        self.previous = (t, pos as f32);
        CLICK.store(click, Ordering::SeqCst);
        cx.notify()
    }
}
