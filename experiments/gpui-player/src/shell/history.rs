use super::*;
use neri_platform::api::netease::{client::NeteaseClient, scrobble::NeteaseScrobble};
use std::{
    sync::{Arc, Weak, mpsc},
    time::Instant,
};

#[derive(Default)]
struct Clock {
    since: Option<Instant>,
    elapsed: Duration,
}
impl Clock {
    fn update(&mut self, now: Instant, playing: bool) {
        if let Some(last) = self.since.take() {
            self.elapsed += now.saturating_duration_since(last);
        }
        self.since = playing.then_some(now);
    }
    fn finish(&mut self, now: Instant) -> Option<u64> {
        self.update(now, false);
        let seconds = std::mem::take(&mut self.elapsed).as_secs();
        (seconds >= 1).then_some(seconds)
    }
}
struct Listen {
    id: u64,
    duration: u64,
    account: String,
    clock: Clock,
}
#[derive(Default)]
pub(super) struct History {
    active: Option<Listen>,
    writer: Option<mpsc::Sender<(String, NeteaseScrobble)>>,
    lifetime: Arc<()>,
    recorded: Vec<NeteaseScrobble>,
}
fn writer(api: Arc<NeteaseClient>, live: Weak<()>) -> mpsc::Sender<(String, NeteaseScrobble)> {
    let (tx, rx) = mpsc::channel::<(String, NeteaseScrobble)>();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return;
        };
        let name = std::env::var("COMPUTERNAME")
            .or_else(|_| std::fs::read_to_string("/etc/hostname"))
            .unwrap_or_else(|_| "NeriPlayer".into());
        for (account, listen) in rx {
            if live.upgrade().is_none() {
                break;
            }
            let result = rt.block_on(api.scrobble(&listen, &account, name.trim(), false));
            #[cfg(all(windows, debug_assertions))]
            if live::RUN.get().is_some() && matches!(result, Ok(true)) {
                live::SENT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                println!("PASS history writer accepted");
            }
            if result.is_err() {
                eprintln!("NetEase listening history upload failed")
            }
        }
    });
    tx
}
impl Shell {
    pub(super) fn observe(&mut self, a: &Audio) {
        if !self.state.sync_history {
            return;
        }
        if self.history.active.is_none() && a.engine.is_playing {
            let Some(t) = a
                .queue
                .current()
                .filter(|t| t.source == neri_model::TrackSource::Netease)
            else {
                return;
            };
            let Ok(id) = t.id.parse() else { return };
            let account = if self.smoke {
                "fixture".into()
            } else {
                let Some(key) = self
                    .cloud
                    .session
                    .as_ref()
                    .and_then(|api| api.comment_account())
                else {
                    return;
                };
                key
            };
            self.history.active = Some(Listen {
                id,
                duration: t.duration_ms / 1000,
                account,
                clock: Clock::default(),
            });
        }
        if let Some(active) = &mut self.history.active {
            active.clock.update(Instant::now(), a.engine.is_playing)
        }
    }
    pub(super) fn finish_listen(&mut self, completed: bool) {
        let Some(mut active) = self.history.active.take() else {
            return;
        };
        let Some(seconds) = active.clock.finish(Instant::now()) else {
            return;
        };
        let Ok(listen) = NeteaseScrobble::new(active.id, seconds, active.duration, completed)
        else {
            return;
        };
        if self.smoke {
            self.history.recorded.push(listen);
            return;
        }
        #[cfg(all(windows, debug_assertions))]
        if live::RUN.get().is_some() {
            println!("Windows history queued {seconds}s completed={completed}");
        }
        let Some(api) = self.cloud.session.clone() else {
            return;
        };
        let h = &mut self.history;
        let tx = h
            .writer
            .get_or_insert_with(|| writer(api, Arc::downgrade(&h.lifetime)));
        let _ = tx.send((active.account, listen));
    }
    pub(super) fn verify_history(&self) {
        let mut c = Clock::default();
        let t = Instant::now();
        c.update(t, true);
        c.update(t + Duration::from_millis(999), false);
        assert_eq!(c.finish(t + Duration::from_secs(20)), None);
        c.update(t, true);
        c.update(t + Duration::from_millis(500), false);
        c.update(t + Duration::from_secs(10), true);
        assert_eq!(c.finish(t + Duration::from_millis(10500)), Some(1));
        assert_eq!(c.finish(t + Duration::from_secs(11)), None);
        assert_eq!(self.history.recorded.len(), 1);
        println!(
            "PASS NetEase 1s report: subsecond ignored, pause excluded, one completed selection, offline only"
        )
    }
}
