//! NowPlaying.scss cover-mode layout for the large desktop fixture.
use gpui::{prelude::*, *};
use image::{Frame, Rgba, RgbaImage};
use std::{collections::HashMap, sync::Arc};

type Texture = Arc<RenderImage>;
struct Deck {
    url: String,
    id: String,
    art: Texture,
    title: String,
    artist: String,
    album: String,
}
#[derive(Default)]
pub struct TrackFlow {
    current: Option<Deck>,
    previous: Option<Deck>,
    start: Option<std::time::Instant>,
    art_start: Option<std::time::Instant>,
    pub intent: Option<(String, bool)>,
    sign: f32,
    motion: f32,
    fade: f32,
    meta: f32,
    pub samples: usize,
}
impl TrackFlow {
    pub fn finished(&self, forward: bool) -> bool {
        self.samples > 0 && self.previous.is_none() && self.sign == if forward { 1. } else { -1. }
    }
}
impl Controls {
    pub fn sync_track(&mut self, a: &crate::audio::Audio, animate: bool, win: &mut Window) {
        let Some(t) = a.queue.current() else {
            self.flow = Default::default();
            return;
        };
        let f = &mut self.flow;
        let same = f
            .current
            .as_ref()
            .is_some_and(|v| v.url == t.url && v.id == t.id);
        let art = a
            .cover
            .as_ref()
            .map(|c| c.image.clone())
            .unwrap_or_else(|| self.cover.clone());
        if !same {
            let forward = f
                .intent
                .take()
                .filter(|(key, _)| key == &t.url)
                .is_none_or(|(_, forward)| forward);
            f.previous = f.current.take().filter(|_| animate);
            f.sign = if forward { 1. } else { -1. };
            f.samples = 0;
            f.start = f.previous.as_ref().map(|_| std::time::Instant::now());
            f.art_start = None;
            f.current = Some(Deck {
                url: t.url.clone(),
                id: t.id.clone(),
                art: art.clone(),
                title: String::new(),
                artist: String::new(),
                album: String::new(),
            });
        }
        let deck = f.current.as_mut().unwrap();
        deck.art = art;
        deck.title.clone_from(&t.title);
        deck.artist.clear();
        deck.artist
            .push_str(crate::shell::song_row::artist(&t.artist));
        deck.album.clear();
        deck.album.push_str(crate::shell::song_row::album(&t.album));
        if !a.queue.detached()
            && let Some(i) = a.queue.current_index
        {
            use std::fmt::Write;
            if !deck.album.is_empty() {
                deck.album.push_str(" · ");
            }
            let _ = write!(deck.album, "{}/{}", i + 1, a.queue.tracks.len());
        }
        if let Some(start) = f.start {
            let meta_ms = start.elapsed().as_secs_f32() * 1000.;
            let waiting = a.cover_request.is_some();
            let ms = if waiting {
                0.
            } else {
                f.art_start
                    .get_or_insert_with(std::time::Instant::now)
                    .elapsed()
                    .as_secs_f32()
                    * 1000.
            };
            if ms >= 620. || !animate {
                f.previous = None;
                f.start = None;
                return;
            }
            let ease =
                |duration: f32| crate::shell::ease((ms / duration).min(1.), [0.25, 0.1, 0.25, 1.]);
            f.motion = crate::shell::ease(ms / 620., [0.22, 1., 0.36, 1.]);
            f.fade = ease(300.);
            f.meta = crate::shell::ease((meta_ms / 220.).min(1.), [0.25, 0.1, 0.25, 1.]);
            if ms > 5. && ms < 220. && f.meta > f.fade && f.fade > 0. && f.motion < 1. {
                f.samples += 1;
            }
            if !waiting || meta_ms < 220. {
                win.request_animation_frame();
            }
        }
    }
}
pub(crate) fn svg_pixels(bytes: &[u8], side: u32) -> RgbaImage {
    let tree = resvg::usvg::Tree::from_data(bytes, &Default::default()).unwrap();
    let scale = side as f32 / tree.size().width();
    let mut pix = resvg::tiny_skia::Pixmap::new(side, side).unwrap();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pix.as_mut(),
    );
    RgbaImage::from_fn(side, side, |x, y| {
        let c = pix.pixel(x, y).unwrap().demultiply();
        Rgba([c.red(), c.green(), c.blue(), c.alpha()])
    })
}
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
    pub flow: TrackFlow,
    angle: f32,
    last_frame: Option<std::time::Instant>,
    cover: Texture,
    labels: HashMap<&'static str, (Texture, f32, f32)>,
}
pub fn lyric_left(w: f32) -> f32 {
    w * 0.46 + (w * 0.025).clamp(24., 64.)
}
fn column_width(w: f32) -> f32 {
    (w / 3.).max(340.).min((w * 0.46 - 36.).max(280.))
}
// Match the diameter of the original player thumb, including at the start of a track.
pub const PROGRESS_HEIGHT: f32 = 8.;
pub fn progress_bar(progress: f32, active: u32, inactive: u32) -> Div {
    div()
        .w_full()
        .h(px(PROGRESS_HEIGHT))
        .rounded_full()
        .bg(rgba(inactive))
        .when(progress > 0., |bar| {
            bar.child(
                div()
                    .h_full()
                    .w(relative(progress.min(1.)))
                    .min_w(px(PROGRESS_HEIGHT))
                    .rounded_full()
                    .bg(rgb(active)),
            )
        })
}
pub fn spread(w: f32) -> f32 {
    column_width(w) / 340.
}
pub fn glyph_scale(w: f32) -> f32 {
    spread(w).sqrt().clamp(1., 1.45)
}
pub fn cover_size(w: f32, h: f32) -> f32 {
    (column_width(w).min((h - 410.).max(86.)) * 0.7).max(86.)
}
pub fn row_spacing(w: f32, h: f32) -> f32 {
    1. + ((h - cover_size(w, h) - 410.) / 300.).clamp(0., 0.5)
}
pub fn geometry(w: f32, h: f32) -> (f32, f32) {
    let center = w * 0.23;
    let size = cover_size(w, h);
    let extra = 261. * (row_spacing(w, h) - 1.);
    (
        center,
        ((h + size - extra) * 0.5 - 89.).min(h - 292. - extra),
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
        load!("folder", "header", "album", "title", "artist", "local");
        // Keep high-DPI glyphs resident; no SVG parsing during playback.
        macro_rules! glyphs {
            ($($key:literal => $size:literal),*) => {$({
                let bytes = include_bytes!(concat!("../assets/player/",$key,".svg"));
                let pixels = svg_pixels(bytes, $size * 3);
                labels.insert($key, (texture(pixels), $size as f32, $size as f32));
            })*};
        }
        glyphs!(
            "keyboard_arrow_down"=>24, "more_vert"=>23, "shuffle"=>21, "heartbeat"=>21,
            "skip_previous"=>29, "skip_next"=>29, "play"=>27, "pause"=>27,
            "repeat"=>21, "repeat_one"=>21, "favorite"=>21, "liked"=>21,
            "queue_music"=>20, "timer"=>20, "volume_up"=>21, "mute"=>21,
            "tune"=>20, "playlist_add"=>21
        );
        Self {
            cover,
            labels,
            angle: 0.,
            last_frame: None,
            flow: Default::default(),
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
        elapsed: f32,
        audio: Option<&crate::audio::Audio>,
        ui: Visibility,
        flying: bool,
        shell: Option<&crate::shell::Shell>,
    ) -> Div {
        let (cx, base) = geometry(w, h);
        let size = cover_size(w, h);
        let slider_width = size;
        let label_width = column_width(w);
        let scale = glyph_scale(w);
        let spacing = row_spacing(w, h);
        let track_y = base + 90. * spacing;
        let transport = base + 198. * spacing;
        let dock = base + 261. * spacing;
        let radius = 26. * scale;
        let y = base - size;
        let art = audio
            .and_then(|a| a.cover.as_ref().map(|c| c.image.clone()))
            .unwrap_or_else(|| self.cover.clone());
        let cover = rect(cx - size / 2., y, size, size);
        let layers = |width: f32| {
            let picture = |img_src: Texture, off: f32, zoom: f32, alpha: f32| {
                let margin = width * (1. - zoom) / 2.;
                let node = img(img_src).size_full();
                rect(margin + off, margin, width * zoom, width * zoom)
                    .opacity(alpha)
                    .child(if ui.disc {
                        node.rounded_full()
                    } else {
                        node.rounded(px(24.))
                    })
            };
            let flow = &self.flow;
            let mut d = div().size_full().relative();
            if let Some(old) = &flow.previous {
                let p = flow.motion;
                if flow.fade < 1. {
                    d = d.child(picture(
                        old.art.clone(),
                        -18. * flow.sign * p,
                        1. + 0.022 * p,
                        1. - flow.fade,
                    ));
                }
                d.child(picture(
                    art.clone(),
                    22. * flow.sign * (1. - p),
                    0.972 + 0.028 * p,
                    flow.fade,
                ))
            } else {
                d.child(picture(art.clone(), 0., 1., 1.))
            }
        };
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
                        .when(!flying, |d| d.child(layers(size * 0.7))),
                )
        } else {
            cover.rounded(px(24.)).child(layers(size))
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
                rect(cx - radius, transport - radius, radius * 2., radius * 2.)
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
            ("title", cx, base + 29. * spacing, 1.),
            ("artist", cx, base + 53. * spacing, 0.78),
            ("shuffle", cx - 123., transport, 0.87),
            ("skip_previous", cx - 65., transport, 0.87),
            ("pause", cx, transport, 1.),
            ("skip_next", cx + 65., transport, 0.87),
            ("repeat", cx + 123., transport, 0.87),
            ("favorite", cx - 120., dock, 0.72),
            ("queue_music", cx - 72., dock, 0.72),
            ("timer", cx - 24., dock, 0.72),
            ("volume_up", cx + 24., dock, 0.72),
            ("tune", cx + 72., dock, 0.72),
            ("playlist_add", cx + 120., dock, 0.72),
        ] {
            let control = y >= transport;
            let x = if control {
                cx + (x - cx) * spread(w)
            } else {
                x
            };
            let factor = if control {
                scale
            } else if matches!(key, "title" | "artist") {
                scale.min(1.25)
            } else {
                1.
            };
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
                            rect(x - label_width / 2., y - 15., label_width, 30.)
                                .text_center()
                                .line_height(px(30.))
                                .opacity(alpha)
                                .text_size(px(if key == "title" { 22. } else { 14. } * factor))
                                .child(text),
                        );
                        continue;
                    }
                    "title" | "artist" | "album" => {
                        let track = audio.queue.current().unwrap();
                        let (label, size) = match key {
                            "title" => (track.title.clone(), 22.),
                            "artist" => (
                                crate::shell::song_row::artist(&track.artist).to_owned(),
                                14.,
                            ),
                            _ if audio.queue.detached() => {
                                (crate::shell::song_row::album(&track.album).to_owned(), 13.)
                            }
                            _ => (
                                format!(
                                    "{}{}/{}",
                                    match crate::shell::song_row::album(&track.album) {
                                        "" => String::new(),
                                        album => format!("{album} · "),
                                    },
                                    audio.queue.current_index.unwrap() + 1,
                                    audio.queue.tracks.len()
                                ),
                                13.,
                            ),
                        };
                        let label_view = |label: String, opacity: f32| {
                            rect(x - label_width / 2., y - 15., label_width, 30.)
                                .text_center()
                                .truncate()
                                .line_height(px(30.))
                                .opacity(alpha * opacity)
                                .text_size(px(size * factor))
                                .child(label)
                        };
                        let mut opacity = 1.;
                        if let Some(old) = &self.flow.previous
                            && self.flow.meta < 1.
                        {
                            let prior = match key {
                                "title" => &old.title,
                                "artist" => &old.artist,
                                _ => &old.album,
                            };
                            if prior != &label {
                                opacity = self.flow.meta;
                                page = page.child(label_view(prior.clone(), 1. - opacity));
                            }
                        }
                        page = page.child(label_view(label, opacity));
                        continue;
                    }
                    _ => {}
                }
            }
            if key == "shuffle"
                && let (Some(s), Some(a)) = (shell, audio)
            {
                let side = self.labels[key].1 * factor;
                page = page.child(
                    rect(x - side / 2., y - side / 2., side, side)
                        .opacity(if a.queue.shuffle || a.queue.heartbeat.is_some() {
                            1.
                        } else {
                            0.57
                        })
                        .child(s.shuffle_glyph(a, side, true)),
                );
                continue;
            }
            let (key, alpha) = match (key, audio) {
                ("pause", Some(a)) if !a.engine.is_playing => ("play", 1.),
                ("favorite", Some(a)) if shell.is_some_and(|s| s.player_liked(a)) => ("liked", 1.),
                ("volume_up", _) if shell.is_some_and(|s| s.player_muted()) => ("mute", 1.),
                ("shuffle", Some(a)) if a.queue.heartbeat.is_some() => ("heartbeat", 1.),
                ("shuffle", Some(a)) => (key, if a.queue.shuffle { 1. } else { 0.57 }),
                ("repeat", Some(a)) => match a.queue.repeat_mode {
                    neri_model::RepeatMode::One => ("repeat_one", 1.),
                    neri_model::RepeatMode::Off => (key, 0.57),
                    _ => (key, 1.),
                },
                _ => (key, alpha),
            };
            let (tex, width, height) = &self.labels[key];
            let (width, height) = (width * factor, height * factor);
            let y = y + match key {
                "title" => 2.,
                "album" | "artist" => 1.,
                _ => 0.,
            };
            page = page.child(
                rect(x - width / 2., y - height / 2., width, height)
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
                rect(x, track_y + 10., 45., 18.)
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
                        track_y + 10.,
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
        page.child(
            rect(
                cx - slider_width / 2.,
                track_y.round() - PROGRESS_HEIGHT / 2.,
                slider_width,
                PROGRESS_HEIGHT,
            )
            .child(progress_bar(progress, 0xf0ddd1, 0xffffff59)),
        )
    }
}
