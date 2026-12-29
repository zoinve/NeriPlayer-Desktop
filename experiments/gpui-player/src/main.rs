#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use gpui::{prelude::*, *};
use std::time::Instant;
mod amll;
mod artwork;
mod audio;
mod controls;
mod local;
mod shell;

fn live_glass(tint: u32) -> impl IntoElement {
    backdrop(tint, 14., 24., 1.4)
}
fn backdrop(tint: u32, corner: f32, sigma: f32, saturation: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, win, _| {
            let mut q = fill(bounds, rgba(tint));
            q.corner_radii = Corners::all(px(corner));
            win.paint_backdrop_quad(q, sigma, saturation);
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

const LINES: [&str; 12] = [
    "海边的车站刚刚醒来",
    "玻璃窗上映出一片橙色",
    "潮水绕过旧灯塔",
    "第一班车穿过清晨",
    "远处的山还留着雾",
    "我在地图上画一个圆",
    "风把云推向码头",
    "白色的船离开了岸",
    "沿着海岸慢慢向北",
    "车窗外的光忽明忽暗",
    "一只飞鸟追着浪花",
    "下一个站台就在前方",
];
const MODES: [&str; 4] = ["static", "motion", "blur", "both"];
struct Player {
    backdrop: artwork::Backdrop,
    profile_player: bool,
    shell: Option<shell::Shell>,
    audio: Option<audio::Audio>,
    check: bool,
    controls: controls::Controls,
    reference: bool,
    start: Instant,
    last: f32,
    gaps: Vec<f32>,
    steps: Vec<(f32, f32)>,
    previous: (f32, f32),
    phase: usize,
}
impl Render for Player {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.start.elapsed().as_secs_f32();
        if self.profile_player && self.shell.is_some() && self.audio.is_none() {
            self.profile_start(cx);
        }
        let mut slide = 1.;
        let mut underlay = None;
        let mut flight = None;
        let mut flying = false;
        if self.shell.is_some() {
            self.update_client(t, cx);
            let s = self.shell.as_mut().unwrap();
            slide = s.slide(win);
            flight = s.flight(self.audio.as_ref(), win);
            flying = s.cover_flying();
            if (!s.expanded && slide == 0.) || self.audio.is_none() {
                self.backdrop = Default::default();
                self.controls.flow = Default::default();
                self.controls.stop_spin();
                return self
                    .client_view(win, cx)
                    .children(flight)
                    .children(self.queue_layer(win, cx))
                    .children(self.picker_overlay(win, cx))
                    .children(self.removal_dialog(cx))
                    .children(self.cloud_dialog(win, cx))
                    .children(self.tag_dialog(cx))
                    .into_any_element();
            }
            if slide < 1. {
                let height = f32::from(win.viewport_size().height);
                underlay = Some(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w_full()
                        .h(px(height * (1. - slide)))
                        .overflow_hidden()
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .w_full()
                                .h(px(height))
                                .child(self.client_view(win, cx)),
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .bg(black())
                                .opacity(slide * 0.36)
                                .occlude(),
                        ),
                );
            }
        }
        if let Some(audio) = &mut self.audio {
            let size = win.viewport_size();
            let (w, h) = (f32::from(size.width), f32::from(size.height));
            *gpui_renderer_wgpu::NERI_COLORS.lock().unwrap() =
                audio.cover.as_ref().map(|c| c.colors);
            let background = self.shell.as_ref().and_then(|s| {
                let p = &s.state.prefs;
                if !p.cover_blur {
                    return None;
                }
                self.backdrop.frame(
                    audio.cover.as_mut()?,
                    p.cover_radius,
                    p.cover_dim,
                    [w, h],
                    t,
                )
            });
            if background.as_ref().is_some_and(|frame| frame.opacity < 1.) {
                win.request_animation_frame();
            }
            if background.is_none() {
                self.backdrop = Default::default();
            }
            *gpui_renderer_wgpu::NERI_COVER.lock().unwrap() = background;
            let pos = audio.tick();
            if self.profile_player && t >= 6. && self.phase == 0 {
                if self.gaps.is_empty() {
                    println!(
                        "PROFILE start {w}x{h} scale={} cover={} lyrics={} pcm={pos:.3}",
                        win.scale_factor(),
                        audio.cover.is_some(),
                        audio.lyrics.lines.len()
                    );
                } else {
                    self.gaps.push((t - self.last) * 1000.);
                }
                if t >= 28. && self.gaps.len() > 1 {
                    self.gaps.sort_by(f32::total_cmp);
                    let gaps = &self.gaps[1..];
                    println!(
                        "PROFILE pause callbacks={:.2} p95_ms={:.2} pcm={pos:.3}",
                        1000. * gaps.len() as f32 / gaps.iter().sum::<f32>(),
                        gaps[gaps.len() * 95 / 100]
                    );
                    audio.toggle();
                    self.phase = 1;
                }
                if self.gaps.is_empty() {
                    self.gaps.push(0.)
                }
                self.last = t;
            }
            // Sheet/cover transitions drive their own frames. Don't continuously
            // repaint a paused player; reduced-refresh playback uses the shell timer.
            if self
                .shell
                .as_ref()
                .is_none_or(|s| s.needs_player_frame(audio.engine.is_playing))
                || audio.lyrics.browsing()
                || audio.ended
                || audio.stall_pending
            {
                win.request_animation_frame();
            }
            gpui_renderer_wgpu::NERI_CLOCK.store(
                (if self
                    .shell
                    .as_ref()
                    .is_some_and(|s| !s.state.animate_background())
                {
                    0.
                } else {
                    (pos * 12.).floor() / 12.
                })
                .to_bits(),
                std::sync::atomic::Ordering::Relaxed,
            );
            let offset = self.shell.as_ref().map_or(0, |s| {
                if s.state.prefs.static_audio || s.state.prefs.lightweight {
                    *gpui_renderer_wgpu::NERI_AUDIO.lock().unwrap() = (0., 0.);
                }
                audio.lyrics.configure(
                    s.state.translation,
                    s.state.roman,
                    s.state.words,
                    s.state.prefs.translation,
                    s.state.prefs.lyric_face,
                );
                audio.lyrics.advanced = s.state.prefs.advanced;
                audio.lyrics.threshold = s.state.prefs.threshold;
                audio.lyrics.blur_strength = s.state.prefs.blur as f32 / 100.;
                audio.lyrics.size = s.state.lyric_size.clamp(24, 56) as f32;
                audio.lyrics.centered = s.state.lyric_center;
                audio.lyrics.spacing =
                    (s.state.lyric_spacing.clamp(60, 140) as f32).max(audio.lyrics.size * 2.);
                s.state.lyric_offset(audio)
            });
            amll::layout(
                w,
                h,
                pos + offset as f32 / 1000.,
                self.shell.as_ref().is_none_or(|s| s.state.blur),
                Some(&mut audio.lyrics),
            );
            if self.check && audio.queue.tracks.len() == 2 {
                // With two fixtures, exercise both transport buttons and let
                // the first file end naturally before capturing the second.
                match self.phase {
                    0 if t > 1. => {
                        audio.advance(true);
                        assert_eq!(audio.queue.current_index, Some(1));
                        self.phase = 1;
                    }
                    1 if t > 2. => {
                        audio.advance(false);
                        assert_eq!(audio.queue.current_index, Some(0));
                        self.phase = 2;
                    }
                    2 if audio.queue.current_index == Some(1) && pos > 1.6 => {
                        gpui_renderer_wgpu::CAPTURE
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                        self.phase = 3;
                    }
                    3 => {
                        if let Some((w, h, pixels)) = gpui_renderer_wgpu::FRAME.get() {
                            image::save_buffer(
                                "gpui-queue.png",
                                pixels,
                                *w,
                                *h,
                                image::ColorType::Rgba8,
                            )
                            .unwrap();
                            println!("PASS next, previous, automatic advance at {t:.2}s");
                            cx.quit();
                        }
                    }
                    _ => {}
                }
            } else if self.check {
                if (4.0..16.0).contains(&t) {
                    self.gaps.push((t - self.last) * 1000.);
                    if pos % 2. < 0.8 {
                        self.steps
                            .push((audio.raw - self.previous.0, pos - self.previous.1));
                    }
                }
                self.previous = (audio.raw, pos);
                self.last = t;
                if t >= [1., 2., 3., 4., 16.][self.phase.min(4)] && self.phase < 5 {
                    println!(
                        "check {} wall={t:.3} pos={:.3} visual={pos:.3} playing={} peak={:.5}",
                        self.phase, audio.raw, audio.engine.is_playing, audio.peak
                    );
                    match self.phase {
                        0 => audio.toggle(),
                        1 => audio.toggle(),
                        2 => audio.seek(if audio.streaming() { 120000 } else { 10000 }),
                        4 => {
                            for (name, mut steps) in [
                                ("raw", self.steps.iter().map(|v| v.0).collect::<Vec<_>>()),
                                ("visual", self.steps.iter().map(|v| v.1).collect::<Vec<_>>()),
                            ] {
                                steps.sort_by(f32::total_cmp);
                                let n = steps.len();
                                if n > 0 {
                                    println!(
                                        "scroll {name} n={n} repeated={} p95_ms={:.2} max_ms={:.2}",
                                        steps.iter().filter(|&&v| v == 0.).count(),
                                        steps[n * 95 / 100] * 1000.,
                                        steps[n - 1] * 1000.
                                    );
                                }
                            }
                            let g = &mut self.gaps;
                            g.sort_by(f32::total_cmp);
                            if !g.is_empty() {
                                println!(
                                    "audio hz={:.2} p95={:.2} max={:.2}",
                                    1000. * g.len() as f32 / g.iter().sum::<f32>(),
                                    g[g.len() * 95 / 100],
                                    g.last().unwrap()
                                );
                            }
                            cx.quit();
                        }
                        _ => {}
                    }
                    self.phase += 1;
                }
            }
            let duration = audio.engine.duration_ms;
            let dy = h * (1. - slide);
            if slide < 1. {
                for row in gpui_renderer_wgpu::NERI_ROWS.lock().unwrap().iter_mut() {
                    row[1] += 1. - slide;
                    row[12] += 1. - slide;
                }
            }
            self.controls.sync_track(audio, !flying && slide == 1., win);
            if self.shell.as_ref().is_some_and(|s| s.state.player_ui.disc) {
                self.controls
                    .spin(w, h, dy, win.scale_factor(), audio.engine.is_playing);
            } else {
                self.controls.stop_spin()
            }
            let sheet = self
                .shell
                .as_ref()
                .and_then(|s| s.more_sheet(audio, w, h, cx));
            let (center, base) = controls::geometry(w, h);
            let slider = controls::cover_size(w, h);
            let spacing = controls::row_spacing(w, h);
            let radius = 26. * controls::glyph_scale(w) + 2.;
            let page = self
                .controls
                .view(
                    w,
                    h,
                    pos,
                    Some(audio),
                    self.shell
                        .as_ref()
                        .map(|s| s.state.player_ui)
                        .unwrap_or_default(),
                    flying,
                    self.shell.as_ref(),
                )
                .when(audio.lyrics.browsing(), |d| {
                    d.child(
                        div()
                            .absolute()
                            .right(px(30.))
                            .bottom(px(12.))
                            .text_sm()
                            .child("点按歌词跳转 · 停止滚动 4 秒后自动跟随"),
                    )
                })
                .when_some(self.shell.as_ref(), |v, s| {
                    v.track_focus(&s.focus)
                        .on_key_down(cx.listener(Self::keys))
                        .on_any_mouse_down(cx.listener(Self::mouse_key))
                })
                .on_scroll(cx.listener(move |this, e: &ScrollEvent, _, cx| {
                    if f32::from(e.position.x) >= controls::lyric_left(w) - 16. {
                        if let Some(a) = &mut this.audio {
                            let delta = f32::from(e.delta.pixel_delta(px(a.lyrics.spacing)).y);
                            a.lyrics.scroll(pos + offset as f32 / 1000., delta);
                            cx.notify();
                        }
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let x = f32::from(event.position.x);
                        let y = f32::from(event.position.y);
                        let audio = this.audio.as_mut().unwrap();
                        if x > controls::lyric_left(w) - 16. && y >= 136. && y < h - 36. {
                            if let Some(&(_, ms)) = audio
                                .lyrics
                                .hits
                                .iter()
                                .filter(|(cy, _)| (y - cy).abs() <= audio.lyrics.spacing * 0.5)
                                .min_by(|a, b| (y - a.0).abs().total_cmp(&(y - b.0).abs()))
                            {
                                audio.lyrics.follow();
                                audio.seek(ms.saturating_add_signed(-i64::from(offset)));
                                cx.notify();
                            }
                        } else if (x - center).abs() < radius
                            && (y - base - 198. * spacing).abs() < radius
                        {
                            if this.shell.is_some() {
                                this.toggle_client(cx)
                            } else {
                                audio.toggle();
                            }
                        } else if (y - base - 198. * spacing).abs() < 24.
                            && ((x - center).abs() - 65. * controls::spread(w)).abs() < 24.
                        {
                            if this.shell.is_some() {
                                this.step_queue(x > center, cx);
                                cx.notify();
                            } else {
                                audio.advance(x > center);
                            }
                        } else if (y - base - 90. * spacing).abs() < 14.
                            && (x - center).abs() <= slider / 2.
                            && duration > 0
                        {
                            audio.seek(
                                (((x - center) / slider + 0.5).clamp(0., 1.) * duration as f32)
                                    as u64,
                            );
                            cx.notify();
                        } else if (x - 47.).abs() < 24. && (y - 87.).abs() < 24. {
                            if let Some(shell) = &mut this.shell {
                                shell.expanded = false;
                                cx.notify();
                            } else {
                                cx.quit();
                            }
                        } else if this.shell.is_some() {
                            this.expanded_controls(x, y, w, center, base, spacing, cx);
                        }
                    }),
                )
                .children(sheet);
            return div()
                .size_full()
                .relative()
                .overflow_hidden()
                .children(underlay)
                .child(page.absolute().top(px(dy)).left_0())
                .children(flight)
                .children(self.player_comments_layer(win, cx))
                .children(self.queue_layer(win, cx))
                .children(self.picker_overlay(win, cx))
                .when(
                    cfg!(windows) && self.shell.is_some() && !win.is_fullscreen(),
                    |d| d.child(shell::caption(win, true, false)),
                )
                .into_any_element();
        }
        if self.reference && t >= 1. {
            if let Some((w, h, pixels)) = gpui_renderer_wgpu::FRAME.get() {
                image::save_buffer(
                    "gpui-reference.png",
                    pixels,
                    *w,
                    *h,
                    image::ColorType::Rgba8,
                )
                .unwrap();
                cx.quit();
            } else {
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        let glass = std::env::var("NERI_GLASS_SCENE").ok();
        let period = if glass.is_some() { 5. } else { 16. };
        let phase = (t / period) as usize;
        if phase != self.phase {
            let g = &mut self.gaps;
            if !g.is_empty() {
                g.sort_by(f32::total_cmp);
                println!(
                    "{} {:?} scale={} n={} hz={:.2} p95={:.1} slow={:.1}% max={:.1}",
                    if glass.is_some() {
                        ["dynamic", "dynamic+glass", "scroll", "scroll+glass"][self.phase]
                    } else {
                        MODES[self.phase]
                    },
                    win.viewport_size(),
                    win.scale_factor(),
                    g.len(),
                    1000. * g.len() as f32 / g.iter().sum::<f32>(),
                    g[g.len() * 95 / 100],
                    100. * g.iter().filter(|v| **v > 25.).count() as f32 / g.len() as f32,
                    g.last().unwrap()
                );
            }
            g.clear();
            self.phase = phase;
            if phase >= 4 {
                cx.quit();
            }
        }
        let local = t % period;
        if local >= period / 4. {
            self.gaps.push((t - self.last) * 1000.);
        }
        self.last = t;
        win.request_animation_frame();
        let viewport = win.viewport_size();
        let (w, h) = (f32::from(viewport.width), f32::from(viewport.height));
        if let Some(scene) = glass {
            let scroll = if self.reference {
                scene.starts_with("scroll")
            } else {
                phase >= 2
            };
            let active = if self.reference {
                scene.contains("glass")
            } else {
                phase % 2 == 1
            };
            let time = if self.reference {
                if scene.ends_with('2') { 3.4f32 } else { 0.3 }
            } else {
                local
            };
            gpui_renderer_wgpu::NERI_CLOCK.store(
                (if scroll { 0. } else { time }).to_bits(),
                std::sync::atomic::Ordering::Relaxed,
            );
            let mut root = div().relative().size_full().overflow_hidden();
            if scroll {
                for i in 0..(h / 64.) as usize + 2 {
                    let y = i as f32 * 64. - (time * 180.) % 64.;
                    let index = i + (time * 180. / 64.) as usize;
                    root = root.child(
                        div()
                            .absolute()
                            .top(px(y))
                            .left_0()
                            .w_full()
                            .h(px(62.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(
                                [0x27324e, 0x537e96, 0x512c56, 0x243347, 0xad5966][index % 5]
                            ))
                            .text_color(rgb(0xffffff))
                            .child(format!("{index:02}   {}", LINES[index % LINES.len()])),
                    );
                }
            }
            if active {
                root = root.child(
                    div()
                        .absolute()
                        .left(px(w / 2. - 100.))
                        .top(px(h / 2. - 128.))
                        .w(px(200.))
                        .h(px(256.))
                        .child(live_glass(0x24212c01)),
                );
            }
            if active && scene.contains("stack") {
                let dx = if self.reference {
                    0.
                } else {
                    (time * 3.).sin() * 36.
                };
                root = root
                    .child(
                        div()
                            .absolute()
                            .left(px(w / 2. - 80.))
                            .top(px(h / 2. - 24.))
                            .w(px(160.))
                            .h(px(48.))
                            .bg(rgb(0x42d9a2)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(w / 2. - 60. + dx))
                            .top(px(h / 2. - 90.))
                            .w(px(120.))
                            .h(px(180.))
                            .child(backdrop(0x00000001, 12., 12., 1.1)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(w / 2. - 4.))
                            .top(px(h / 2. - 4.))
                            .size(px(8.))
                            .bg(rgb(0xfefefe)),
                    );
            }
            return root.into_any_element();
        }
        let blur = self.reference || phase & 2 != 0;
        let t = if self.reference { 1.1 } else { t };
        let rate = if blur { 12. } else { 30. };
        let clock = if self.reference {
            13. / 12.
        } else if phase & 1 != 0 {
            (local * rate).floor() / rate
        } else {
            0.
        };
        gpui_renderer_wgpu::NERI_CLOCK.store(clock.to_bits(), std::sync::atomic::Ordering::Relaxed);
        amll::layout(w, h, t, blur, None);
        // The standalone Vue reference has no backend progress events.
        self.controls
            .view(
                w,
                h,
                if self.reference {
                    std::env::var("NERI_REFERENCE_SECONDS")
                        .ok()
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0.)
                } else {
                    t
                },
                None,
                Default::default(),
                false,
                None,
            )
            .into_any_element()
    }
}

fn main() {
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new(neri_mod::SANDBOX_ARGUMENT))
    {
        neri_mod::run_sandbox();
        return;
    }
    let mut args = std::env::args().skip(1);
    let mode = args.next();
    if mode.as_deref() == Some("--check-route") {
        return shell::routing::check(args.collect());
    }
    if mode.as_deref() == Some("--check-sync") {
        return shell::import::replica::check(args.collect());
    }
    if mode.as_deref() == Some("--check-room-online") {
        return shell::together::check_online();
    }
    #[cfg(all(windows, debug_assertions))]
    let _live_dir = match mode.as_deref() {
        Some("--check-netease-hearts") => return shell::live::check_hearts(),
        Some("--check-netease-live") => Some(shell::live::prepare(
            Some(args.next().expect("local WAV fixture").into()),
            None,
        )),
        Some("--check-netease-stream") => Some(shell::live::prepare(
            None,
            Some(args.next().expect("loopback port").parse().unwrap()),
        )),
        _ => None,
    };
    #[cfg(all(windows, debug_assertions))]
    let mode = if _live_dir.is_some() {
        Some("--library".to_owned())
    } else {
        mode
    };
    let client = matches!(
        mode.as_deref(),
        None | Some("--library" | "--check-client" | "--autostart")
    );
    let smoke = mode.as_deref() == Some("--check-client");
    let profile_player = matches!(mode.as_deref(), Some("--play" | "--library"))
        && std::env::var_os("NERI_PROFILE_PLAYER").is_some();
    let paths = if client {
        args.by_ref().map(std::path::PathBuf::from).collect()
    } else {
        vec![]
    };
    let check = matches!(mode.as_deref(), Some("--check" | "--check-stream"));
    let stream = matches!(mode.as_deref(), Some("--stream" | "--check-stream"));
    let url = stream.then(|| args.next().expect("expected HTTP(S) URL"));
    let lyric_id = (mode.as_deref() == Some("--netease-lyrics")).then(|| {
        args.next()
            .expect("expected song ID")
            .parse::<u64>()
            .expect("invalid song ID")
    });
    let file = match mode.as_deref() {
        Some("--netease-lyrics") => {
            let path = args.next().expect("expected local file");
            assert!(args.next().is_none(), "one song ID per file");
            Some(vec![std::path::PathBuf::from(path)])
        }
        Some("--play" | "--check") => Some(args.map(std::path::PathBuf::from).collect::<Vec<_>>()),
        None
        | Some(
            "--reference" | "--stream" | "--check-stream" | "--benchmark" | "--library"
            | "--check-client" | "--autostart",
        ) => None,
        _ => panic!(
            "usage: probe [--reference | --play FILE... | --netease-lyrics ID FILE | --check FILE | --stream URL | --check-stream URL]"
        ),
    };
    assert!(gpui_renderer_wgpu::NERI_ATLAS.set(amll::atlas()).is_ok());
    let controls = controls::Controls::new();
    let online = url.map(|url| {
        audio::Audio::stream(url).unwrap_or_else(|e| {
            eprintln!("stream: {e}");
            std::process::exit(1);
        })
    });
    gpui_platform::application().run(move |cx| {
        macro_rules! face {
            ($name:literal) => {
                std::borrow::Cow::Borrowed(
                    &include_bytes!(concat!(env!("NERI_ASSETS"), "/", $name, ".ttf"))[..],
                )
            };
        }
        cx.text_system()
            .add_fonts(vec![
                face!("Chrome"),
                face!("Regular"),
                face!("Semibold"),
                face!("Bold"),
            ])
            .expect("native UI fonts");
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.open_window(
            WindowOptions {
                #[cfg(windows)]
                titlebar: Some(TitlebarOptions {
                    appears_transparent: client,
                    ..Default::default()
                }),
                app_id: Some(
                    if client {
                        "io.neriplayer.Native"
                    } else {
                        "neri-gpui-probe"
                    }
                    .into(),
                ),
                window_min_size: Some(size(px(780.), px(520.))),
                window_bounds: Some(
                    if client && smoke && std::env::var_os("NERI_NARROW").is_some() {
                        WindowBounds::Windowed(Bounds::centered(None, size(px(780.), px(520.)), cx))
                    } else if client && smoke && std::env::var_os("NERI_LAN_ROLE").is_some() {
                        WindowBounds::Windowed(Bounds::centered(None, size(px(860.), px(620.)), cx))
                    } else if client && !smoke && !profile_player {
                        WindowBounds::Windowed(Bounds::centered(
                            None,
                            size(px(1150.), px(750.)),
                            cx,
                        ))
                    } else {
                        WindowBounds::Fullscreen(Bounds::new(
                            point(px(0.), px(0.)),
                            size(px(1536.), px(960.)),
                        ))
                    },
                ),
                ..Default::default()
            },
            move |win, cx| {
                println!("GPU {:?}", win.gpu_specs());
                win.set_window_title("NeriPlayer");
                cx.new(|cx: &mut Context<Player>| {
                    if client {
                        cx.on_release(|player, cx| {
                            player.checkpoint(true);
                            cx.quit()
                        })
                        .detach();
                    }
                    Player {
                        backdrop: Default::default(),
                        profile_player,
                        shell: client.then(|| shell::Shell::new(paths, smoke, win, cx)),
                        audio: online
                            .or_else(|| file.map(|paths| audio::Audio::open(paths, lyric_id))),
                        check,
                        controls,
                        reference: std::env::args().any(|arg| arg == "--reference"),
                        start: Instant::now(),
                        last: 0.,
                        phase: 0,
                        gaps: Vec::new(),
                        steps: Vec::new(),
                        previous: (0., 0.),
                    }
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
