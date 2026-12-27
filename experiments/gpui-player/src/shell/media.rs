use super::*;
use neri_playback::media_session::{
    MediaAction, MediaSessionController, PlaybackProgress, TrackMetadata,
};
use std::sync::mpsc;

pub(super) struct Desktop {
    controller: MediaSessionController,
    track: Option<String>,
    volume: Option<u8>,
    last: Option<PlaybackProgress>,
}
impl Desktop {
    pub(super) fn connect(win: &Window, cx: &mut Context<Player>) -> Option<Self> {
        #[cfg(target_os = "windows")]
        let hwnd = match raw_window_handle::HasWindowHandle::window_handle(win)
            .ok()?
            .as_raw()
        {
            raw_window_handle::RawWindowHandle::Win32(h) => {
                Some(h.hwnd.get() as *mut std::ffi::c_void)
            }
            _ => None,
        };
        #[cfg(not(target_os = "windows"))]
        let hwnd = None;
        let handle = win.window_handle();
        let (tx, rx) = mpsc::channel();
        let controller = MediaSessionController::new(hwnd, tx)?;
        let (send, receive) = async_channel::unbounded();
        std::thread::Builder::new()
            .name("native-media-events".into())
            .spawn(move || {
                for event in rx {
                    if send.send_blocking(event).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        cx.spawn(async move |this, cx| {
            while let Ok(event) = receive.recv().await {
                if event == MediaAction::Raise {
                    let _ = handle.update(cx, |_, window, cx| {
                        cx.activate(true);
                        window.activate_window()
                    });
                } else if this
                    .update(cx, |p, cx| p.remote_control(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Some(Self {
            controller,
            track: None,
            volume: None,
            last: None,
        })
    }
    pub(super) fn publish(&mut self, audio: Option<&Audio>, volume: u8) {
        if self.volume != Some(volume) {
            self.controller.set_volume(volume as f32 / 100.);
            self.volume = Some(volume);
        }
        let Some((a, t)) = audio.and_then(|a| Some((a, a.queue.current()?))) else {
            if self.track.take().is_some() {
                self.controller.stop();
                self.last = None;
            }
            return;
        };
        if self.track.as_ref() != Some(&t.url) {
            self.track = Some(t.url.clone());
            self.controller.set_track(TrackMetadata {
                id: format!("{:?}:{}", t.source, t.id),
                title: t.title.clone(),
                artist: t.artist.clone(),
                album: t.album.clone(),
                duration_ms: a.engine.duration_ms.max(t.duration_ms),
                cover_url: t.cover_url.clone(),
            });
            self.last = None;
        }
        let progress = PlaybackProgress {
            playing: a.engine.is_playing,
            position_ms: a.engine.position_ms(),
            rate: a.engine.speed as f64,
        };
        if self.last.is_none_or(|old| {
            old.playing != progress.playing
                || old.rate != progress.rate
                || old.position_ms.abs_diff(progress.position_ms) >= 500
                || (!progress.playing && old.position_ms != progress.position_ms)
        }) {
            self.controller.set_progress(progress);
            self.last = Some(progress);
        }
    }
}
impl Player {
    fn remote_control(&mut self, event: MediaAction, cx: &mut Context<Self>) {
        use MediaAction::*;
        let playing = self.audio.as_ref().is_some_and(|a| a.engine.is_playing);
        match event {
            Play if !playing => self.act(Action::Toggle, cx),
            Pause if playing => {
                self.shell.as_mut().unwrap().cancel_open();
                self.act(Action::Toggle, cx)
            }
            Pause => self.shell.as_mut().unwrap().cancel_open(),
            Toggle => self.act(Action::Toggle, cx),
            Previous | Next => self.act(Action::Next(event == Next), cx),
            SeekTo(ms) => {
                if let Some(a) = &mut self.audio {
                    a.seek(ms);
                }
            }
            SetVolume(v) => {
                let old = self.shell.as_ref().unwrap().state.volume;
                self.act(Action::Volume((v * 100.).round() as i16 - old as i16), cx);
            }
            Quit => {
                self.checkpoint(true);
                cx.quit()
            }
            _ => {}
        }
        cx.notify();
    }
}
