//! NowPlaying.scss cover-mode layout for the large desktop fixture.
use gpui::{prelude::*, *};
use image::{Frame, Rgba, RgbaImage};
use std::{collections::HashMap, sync::Arc};

type Texture = Arc<RenderImage>;
pub fn texture(mut image: RgbaImage) -> Texture {
    for p in image.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([Frame::new(image)]))
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Div {
    div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h))
}
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Visibility {
    pub info: [bool; 5],
    pub disc: bool,
    pub badge: bool,
    pub title: bool,
    pub dock: bool,
}
impl Default for Visibility {
    fn default() -> Self {
        Self {
            info: [true, true, false, false, false],
            disc: false,
            badge: true,
            title: true,
            dock: true,
        }
    }
}
impl Visibility {
    pub fn description(self, a: &crate::audio::Audio) -> String {
        let Some(source) = a.engine.playback_audio_info(0) else {
            return String::new();
        };
        let [format, rate, channels, hz, depth] = self.info;
        let mut parts = Vec::new();
        if format && let Some(c) = source.codec() {
            parts.push(c.to_uppercase())
        }
        if rate && let Some(n) = source.bitrate_kbps() {
            parts.push(format!("{n} kbps"))
        }
        if channels && let Some(n) = source.channel_count() {
            parts.push(format!("{n} ch"))
        }
        if hz && let Some(n) = source.sample_rate_hz() {
            parts.push(format!("{} kHz", n as f32 / 1000.))
        }
        if depth && let Some(n) = source.bit_depth() {
            parts.push(format!("{n} bit"))
        }
        parts.join(" · ")
    }
}
pub struct Controls {
    angle: f32,
    last_frame: Option<std::time::Instant>,
    cover: Texture,
    labels: HashMap<&'static str, (Texture, f32, f32)>,
}
pub fn lyric_left(w: f32) -> f32 {
    (w * 0.46).min(560.) + if w < 980. { 24. } else { 64. }
}
pub fn slider_width(w: f32) -> f32 {
    (w * 0.46 - 36.).clamp(280., 380.)
}
pub fn cover_size(w: f32, h: f32) -> f32 {
    340_f32
        .min(h * 0.40)
        .min(w * 0.46 - 40.)
        .min((h - 410.).max(86.))
}
pub fn geometry(w: f32, h: f32) -> (f32, f32) {
    let center = (w * 0.46).min(560.) * 0.5 + if w < 980. { 0. } else { 12. };
    let size = cover_size(w, h);
    (
        center,
        ((124. + h - 16.) * 0.5 - 2. + (size - 282.) * 0.5).min(h - 292.),
    )
}
impl Controls {
    pub fn new() -> Self {
        let cover = texture(RgbaImage::from_fn(512, 512, |x, y| {
            let u = (x + y + 1) as f32 / 512.;
            let (a, b, v) = if u < 1. {
                ([5., 17., 55.], [219., 128., 67.], u)
            } else {
                ([219., 128., 67.], [71., 115., 203.], u - 1.)
            };
            let channel = |i: usize| (a[i] + (b[i] - a[i]) * v) as u8;
            Rgba([channel(0), channel(1), channel(2), 255])
        }));
        let mut labels = HashMap::new();
        macro_rules! load {
            ($($key:literal),*)=>{$({
                let pixels=image::load_from_memory(include_bytes!(concat!(env!("NERI_ASSETS"),"/",$key,".png"))).unwrap().into_rgba8();
                let (w,h)=pixels.dimensions();
                labels.insert($key,(texture(pixels),w as f32/2.,h as f32/2.));
            })*};
        }
        load!(
            "keyboard_arrow_down",
            "more_vert",
            "folder",
            "header",
            "album",
            "title",
            "artist",
            "local",
            "shuffle",
            "skip_previous",
            "pause",
            "skip_next",
            "repeat",
            "favorite",
            "queue_music",
            "timer",
            "volume_up",
            "tune",
            "playlist_add"
        );
        Self {
            cover,
            labels,
            angle: 0.,
            last_frame: None,
        }
    }
    pub fn spin(&mut self, w: f32, h: f32, dy: f32, scale: f32, playing: bool) {
        let now = std::time::Instant::now();
        if playing && let Some(last) = self.last_frame {
            self.angle = (self.angle
                + now.duration_since(last).as_secs_f32() * std::f32::consts::TAU / 25.)
                % std::f32::consts::TAU;
        }
        self.last_frame = playing.then_some(now);
        let (cx, base) = geometry(w, h);
        let size = cover_size(w, h);
        *gpui_renderer_wgpu::DISC.lock().unwrap() = Some([
            (cx - size * 0.35) * scale,
            (dy + base - size * 0.85) * scale,
            size * 0.7 * scale,
            self.angle,
        ]);
    }
    pub fn stop_spin(&mut self) {
        self.last_frame = None;
        *gpui_renderer_wgpu::DISC.lock().unwrap() = None;
    }
    pub fn view(
        &self,
        w: f32,
        h: f32,
        t: f32,
        elapsed: f32,
        audio: Option<&crate::audio::Audio>,
        ui: Visibility,
        flying: bool,
    ) -> Div {
        let (cx, base) = geometry(w, h);
        let size = cover_size(w, h);
        let slider_width = slider_width(w);
        let y = base - size;
        let art = audio
            .and_then(|a| a.cover.as_ref().map(|c| c.image.clone()))
            .unwrap_or_else(|| self.cover.clone());
        let cover = rect(cx - size / 2., y, size, size);
        let cover = if ui.disc {
            static RECORD: std::sync::OnceLock<Texture> = std::sync::OnceLock::new();
            let record = RECORD.get_or_init(|| {
                texture(RgbaImage::from_fn(680, 680, |x, y| {
                    let (x, y) = (x as f32 - 339.5, y as f32 - 339.5);
                    let r = x.hypot(y) / 340.;
                    let theta = (x.atan2(-y).to_degrees() - 20.).rem_euclid(360.);
                    let a = theta % 180.;
                    let shine = (a / 28.).min((64. - a) / 36.).max(0.)
                        * if theta < 180. { 31. } else { 20. };
                    let base = if r < 0.72 {
                        6.
                    } else if r < 0.82 {
                        25. - 13. * r / 0.82
                    } else if r < 0.97 {
                        12. + 100. * (r - 0.82)
                    } else {
                        27. - 560. * (r - 0.97)
                    };
                    let v = (base
                        + if r < 0.72 {
                            0.
                        } else {
                            shine + if r * 170. % 3. < 1. { 9. } else { 0. }
                        }) as u8;
                    Rgba([v, v, v + 3, 255])
                }))
            });
            cover
                .rounded_full()
                .shadow_xl()
                .child(img(record.clone()).size_full().rounded_full())
                .child(
                    rect(size * 0.15, size * 0.15, size * 0.7, size * 0.7)
                        .when(!flying, |d| d.child(img(art).size_full().rounded_full())),
                )
        } else {
            cover
                .rounded(px(24.))
                .overflow_hidden()
                .child(img(art).size_full().rounded(px(24.)))
        };
        let mut page = div()
            .size_full()
            .relative()
            .overflow_hidden()
            .text_color(white())
            .when(!flying || ui.disc, |d| d.child(cover))
            .when(ui.badge, |d| {
                d.child(
                    rect(cx + size / 2. - 72., base - 37., 62., 27.)
                        .rounded_full()
                        .bg(rgba(0x10101899)),
                )
            })
            .child(
                rect(cx - 26., base + 172., 52., 52.)
                    .rounded_full()
                    .bg(rgb(0xf0ddd1)),
            );
        for (key, x, y, alpha) in [
            ("keyboard_arrow_down", 47., 87., 0.92),
            ("more_vert", w - 47., 87., 0.92),
            ("header", w / 2., 76., 0.6),
            ("album", w / 2., if ui.title { 95. } else { 87. }, 0.87),
            ("folder", cx + size / 2. - 56., base - 24., 0.8),
            ("local", cx + size / 2. - 33., base - 24., 0.8),
            ("title", cx, base + 29., 1.),
            ("artist", cx, base + 53., 0.78),
            ("shuffle", cx - 123., base + 198., 0.87),
            ("skip_previous", cx - 65., base + 198., 0.87),
            ("pause", cx, base + 198., 1.),
            ("skip_next", cx + 65., base + 198., 0.87),
            ("repeat", cx + 123., base + 198., 0.87),
            ("favorite", cx - 120., base + 261., 0.72),
            ("queue_music", cx - 72., base + 261., 0.72),
            ("timer", cx - 24., base + 261., 0.72),
            ("volume_up", cx + 24., base + 261., 0.72),
            ("tune", cx + 72., base + 261., 0.72),
            ("playlist_add", cx + 120., base + 261., 0.72),
        ] {
            if (!ui.badge && matches!(key, "folder" | "local"))
                || (!ui.title && key == "header")
                || (!ui.dock
                    && matches!(
                        key,
                        "favorite"
                            | "queue_music"
                            | "timer"
                            | "volume_up"
                            | "tune"
                            | "playlist_add"
                    ))
            {
                continue;
            }
            if let Some(audio) = audio {
                match key {
                    "folder" if audio.streaming() => continue,
                    "skip_previous" | "skip_next" if audio.queue.current().is_none() => continue,
                    "local" if audio.streaming() => {
                        page = page.child(
                            rect(cx + size / 2. - 72., base - 37., 62., 26.)
                                .text_center()
                                .line_height(px(26.))
                                .text_size(px(12.))
                                .child("在线"),
                        );
                        continue;
                    }
                    "title" | "artist" | "album" if audio.queue.current().is_none() => {
                        let text = match key {
                            "title" => "网络音频",
                            "artist" => "HTTP Range",
                            _ => "在线直链",
                        };
                        page = page.child(
                            rect(x - 170., y - 15., 340., 30.)
                                .text_center()
                                .line_height(px(30.))
                                .opacity(alpha)
                                .text_size(px(if key == "title" { 22. } else { 14. }))
                                .child(text),
                        );
                        continue;
                    }
                    "title" | "artist" | "album" => {
                        let track = audio.queue.current().unwrap();
                        let (label, size) = match key {
                            "title" => (track.title.clone(), 22.),
                            "artist" => (track.artist.clone(), 14.),
                            _ => (
                                format!(
                                    "{} · {}/{}",
                                    track.album,
                                    audio.queue.current_index.unwrap() + 1,
                                    audio.queue.tracks.len()
                                ),
                                13.,
                            ),
                        };
                        page = page.child(
                            rect(x - 170., y - 15., 340., 30.)
                                .text_center()
                                .truncate()
                                .line_height(px(30.))
                                .opacity(alpha)
                                .text_size(px(size))
                                .child(label),
                        );
                        continue;
                    }
                    "pause" if !audio.engine.is_playing => {
                        page = page.child(
                            rect(x - 12., y - 14., 28., 28.)
                                .text_color(rgb(0x141218))
                                .text_center()
                                .text_size(px(21.))
                                .child("▶"),
                        );
                        continue;
                    }
                    _ => {}
                }
            }
            let (tex, width, height) = &self.labels[key];
            let y = y + match key {
                "keyboard_arrow_down" => 5.,
                "more_vert" | "skip_previous" | "skip_next" | "pause" => 3.,
                "title" | "shuffle" | "repeat" | "queue_music" | "tune" | "playlist_add" => 2.,
                "album" | "artist" | "favorite" | "timer" | "volume_up" => 1.,
                _ => 0.,
            };
            page = page.child(
                rect(x - width / 2., y - height / 2., *width, *height)
                    .opacity(alpha)
                    .child(img(tex.clone()).size_full()),
            );
        }
        let duration = audio.map_or(200., |a| a.engine.duration_ms as f32 / 1000.);
        if audio.is_some_and(|a| a.lyrics.lines.is_empty()) {
            page = page.child(
                rect(lyric_left(w), h * 0.4, 350., 48.)
                    .text_size(px(30.))
                    .opacity(0.6)
                    .child("暂无歌词"),
            );
        }
        let progress = (elapsed / duration.max(0.001)).clamp(0., 1.);
        let total = duration as u32;
        let seconds = elapsed as u32;
        for (x, text) in [
            (
                cx - slider_width / 2. + 4.,
                format!("{}:{:02}", seconds / 60, seconds % 60),
            ),
            (
                cx + slider_width / 2. - 40.,
                format!("{}:{:02}", total / 60, total % 60),
            ),
        ] {
            page = page.child(
                rect(x, base + 98., 45., 18.)
                    .font_family("monospace")
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .opacity(0.78)
                    .child(text),
            );
        }
        if let Some(a) = audio {
            let info = ui.description(a);
            if !info.is_empty() {
                page = page.child(
                    rect(
                        cx - slider_width / 2. + 50.,
                        base + 98.,
                        (slider_width - 100.).max(0.),
                        18.,
                    )
                    .text_center()
                    .truncate()
                    .text_size(px(12.))
                    .opacity(0.78)
                    .child(info),
                );
            }
        }
        // WaveformSlider.vue: fixed 500-unit viewBox, 2s cycle and 2px amplitude.
        let wave = move |x: f32| 2. * (x * 0.15 + t * std::f32::consts::PI).sin();
        let slider = canvas(
            |_, _, _| (),
            move |bounds, _, win, _| {
                let pos = |x: f32| {
                    point(
                        bounds.origin.x + px(x * slider_width / 500.),
                        bounds.origin.y + px(4. + wave(x)),
                    )
                };
                let split = 500. * progress;
                for (start, end, width, color) in
                    [(split, 500., 2., 0xffffff59), (0., split, 3., 0xffffffff)]
                {
                    let mut path = PathBuilder::stroke(px(width));
                    path.move_to(pos(start));
                    let mut x = (start / 2.).floor() * 2. + 2.;
                    while x < end {
                        path.line_to(pos(x));
                        x += 2.;
                    }
                    path.line_to(pos(end));
                    if let Ok(stroke) = path.build() {
                        win.paint_path(stroke, rgba(color));
                    }
                }
            },
        )
        .size_full();
        page.child(rect(cx - slider_width / 2., base + 86., slider_width, 8.).child(slider))
            .child(
                rect(
                    cx - 4. + slider_width * (progress - 0.5),
                    base + 86. + wave(500. * progress),
                    8.,
                    8.,
                )
                .rounded_full()
                .bg(rgb(0xedc5ab)),
            )
    }
}
