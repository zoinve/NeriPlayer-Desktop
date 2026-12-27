use super::*;
use crate::audio::Heartbeat;
use std::{cell::RefCell, sync::Arc};

pub(super) fn icon(accent: u32, size: f32) -> Div {
    thread_local! {
        static ICON:RefCell<Option<(u32,Arc<RenderImage>)>>=const {RefCell::new(None)};
    }
    let image = ICON.with_borrow_mut(|cache| {
        if let Some((color, image)) = cache
            && *color == accent
        {
            return image.clone();
        }
        let mut pixels =
            crate::controls::svg_pixels(include_bytes!("../../assets/player/heartbeat.svg"), 56);
        for p in pixels.pixels_mut() {
            p.0[..3].copy_from_slice(&accent.to_be_bytes()[1..]);
        }
        let image = crate::controls::texture(pixels);
        *cache = Some((accent, image.clone()));
        image
    });
    div()
        .flex_none()
        .size(px(size))
        .child(img(image).size_full())
}

mod mode;
pub(super) struct Probe {
    start: std::time::Instant,
    samples: std::cell::Cell<u8>,
}
impl Default for Probe {
    fn default() -> Self {
        Self {
            start: std::time::Instant::now(),
            samples: Default::default(),
        }
    }
}
impl Probe {
    pub(super) fn ready(&self) -> bool {
        if self.start.elapsed().as_millis() < 1900 {
            return false;
        }
        assert_eq!(self.samples.get(), 127, "missing shuffle animation frames");
        println!(
            "PASS shuffle painted badge, crossfade rotation/blur, outline, ECG, scan and pulse"
        );
        true
    }
}
impl Shell {
    fn can_recommend(&self, a: &Audio) -> bool {
        !self.lan.active()
            && self.cloud.uid().is_some()
            && self.cloud.session.is_some()
            && !a.queue.detached()
            && a.queue
                .current()
                .and_then(cloud::heartbeat::song_id)
                .is_some()
    }
    pub(crate) fn shuffle_glyph(
        &self,
        a: &Audio,
        size: f32,
        expanded: bool,
    ) -> impl IntoElement + use<> {
        let h = a.queue.heartbeat.as_ref().filter(|_| !self.lan.active());
        mode::Glyph {
            probe: self.shuffle_probe.clone(),
            expanded,
            size,
            active: h.is_some(),
            badge: !a.queue.shuffle && self.can_recommend(a),
            searching: h.is_some_and(|h| h.searching),
            playing: a.engine.is_playing,
            color: if expanded {
                0xffffff
            } else if a.queue.shuffle || h.is_some() {
                self.state.accent()
            } else if self.state.light {
                0x222226
            } else {
                0xf2f2f5
            },
            reduce: self.state.system.economy,
        }
    }
}
pub(super) fn button(s: &Shell, a: &Audio, cx: &mut Context<Player>) -> impl IntoElement + use<> {
    let label = if a.queue.heartbeat.is_some() {
        "心动模式"
    } else {
        "随机播放"
    };
    row()
        .id("heartbeat-mode")
        .size(px(36.))
        .flex_none()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .hover(|d| d.bg(rgba(0x9888db32)))
        .child(s.shuffle_glyph(a, 20., false))
        .tooltip(move |_, cx| cx.new(|_| batch::Hint(label)).into())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|p, _, _, cx| p.act(Action::CycleShuffle, cx)),
        )
}

impl Player {
    pub(super) fn cycle_shuffle(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(s)) = (&mut self.audio, &mut self.shell) else {
            return;
        };
        if a.queue.heartbeat.is_some() {
            a.queue.stop_heartbeat();
            s.show_notice("已关闭心动模式".into(), cx);
        } else {
            let enable = a.queue.shuffle && s.can_recommend(a);
            a.queue.toggle_shuffle();
            if enable {
                a.queue.heartbeat = Some(Heartbeat {
                    epoch: s.cloud.epoch,
                    searching: true,
                    ..Default::default()
                });
                s.show_notice("正在寻找心动推荐…".into(), cx);
            }
        }
        s.resume.changed();
        self.fill_heartbeat(cx);
        self.refresh();
    }
    pub(super) fn fill_heartbeat(&mut self, cx: &mut Context<Self>) {
        let (Some(a), Some(s)) = (&mut self.audio, &self.shell) else {
            return;
        };
        let q = &mut a.queue;
        if q.heartbeat.is_none() || q.detached() || s.lan.active() || s.smoke {
            return;
        }
        let (Some(i), Some(api), Some(uid)) =
            (q.current_index, s.cloud.session.clone(), s.cloud.uid())
        else {
            return;
        };
        let Some(anchor) = q.tracks.get(i).cloned() else {
            return;
        };
        let h = q.heartbeat.as_mut().unwrap();
        // Invalidate the previous anchor even when this track needs no refill.
        h.request = Arc::new(());
        h.pinned.remove(&anchor.url);
        if h.epoch != s.cloud.epoch
            || h.failures >= 3
            || cloud::heartbeat::song_id(&anchor).is_none()
            || q.list.tracks[i + 1..]
                .iter()
                .filter(|t| h.inserted.contains(&t.url))
                .take(4)
                .count()
                > 3
        {
            h.searching = false;
            return;
        }
        h.searching = true;
        let queued = q.list.tracks.clone();
        let request = h.request.clone();
        let anchor_url = anchor.url.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    cloud::runtime()
                        .map_err(|_| "心动推荐加载失败")?
                        .block_on(cloud::heartbeat::fetch(anchor, queued, api, uid))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let (Some(a), Some(s)) = (&mut p.audio, &mut p.shell) else {
                    return;
                };
                let Some(h) = &mut a.queue.heartbeat else {
                    return;
                };
                if !Arc::ptr_eq(&h.request, &request) {
                    return;
                }
                h.searching = false;
                if h.epoch != s.cloud.epoch
                    || s.cloud.uid() != Some(uid)
                    || s.lan.active()
                    || s.resolving
                    || a.queue.detached()
                    || a.queue.current().is_none_or(|t| t.url != anchor_url)
                {
                    return;
                }
                let (added, error) = match result {
                    Ok(batch) => (a.queue.insert_heartbeat(batch), "暂无新的心动推荐"),
                    Err(message) => (0, message),
                };
                let h = a.queue.heartbeat.as_mut().unwrap();
                let text = if added > 0 {
                    h.failures = 0;
                    format!("已添加 {added} 首心动推荐")
                } else {
                    h.failures += 1;
                    error.to_owned()
                };
                s.resume.changed();
                s.show_notice(text, cx);
                p.refresh();
                cx.notify();
            });
        })
        .detach();
    }
}
