use super::*;
use std::time::Instant;

#[derive(Clone, Copy)]
enum Command {
    Disabled,
    Dispatch(Action),
    Select(usize),
    Queue(bool),
    Playlist,
    Copy,
    Info,
    Reveal,
    Browser,
}
struct Item(u8, &'static str, Command, chrome::Transition);
pub(super) struct Popup {
    at: Point<Pixels>,
    items: Vec<Item>,
    focus: Option<usize>,
    track: Option<(usize, Option<usize>, TrackInfo)>,
    folder: Option<(usize, PathBuf)>,
    link: String,
    start: Instant,
    exit: Option<Instant>,
    capture: bool,
}
impl Popup {
    fn new(at: Point<Pixels>) -> Self {
        Self {
            at,
            items: vec![],
            focus: None,
            track: None,
            folder: None,
            link: String::new(),
            start: Instant::now(),
            exit: None,
            capture: false,
        }
    }
    fn add(&mut self, icon: u8, label: &'static str, cmd: Command) {
        self.items.push(Item(icon, label, cmd, Default::default()))
    }
    pub(super) fn close(&mut self) {
        self.exit.get_or_insert_with(Instant::now);
    }
    fn rect(&self, viewport: Size<Pixels>) -> (f32, f32, f32, f32) {
        let width = 200f32.min(f32::from(viewport.width) - 16.).max(1.);
        let height = (10. + 34. * self.items.len() as f32)
            .min(f32::from(viewport.height) - 16.)
            .max(1.);
        let x = self.at.x.min(viewport.width - px(width + 8.)).max(px(8.));
        let y = self.at.y.min(viewport.height - px(height + 8.)).max(px(8.));
        (x.into(), y.into(), width, height)
    }
    fn show(self, p: &mut Player, w: &mut Window, cx: &mut Context<Player>) {
        let s = p.shell.as_mut().unwrap();
        w.focus(&s.focus, cx);
        s.menu = Some(self);
        cx.notify();
    }
}
pub(super) fn youtube_url(id: &str) -> String {
    if id.is_empty()
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return String::new();
    }
    if let Some(list) = id.strip_prefix("VL") {
        format!("https://music.youtube.com/playlist?list={list}")
    } else {
        format!("https://music.youtube.com/browse/{id}")
    }
}
pub(super) fn netease(d: Div, target: cloud::Section, cx: &mut Context<Player>) -> Div {
    use cloud::Section::*;
    let (kind, id) = match target {
        Artist(id) => ("artist", id),
        Album(id) => ("album", id),
        Playlist(id) => ("playlist", id),
        _ => return d,
    };
    collection(
        d,
        Action::Load(target),
        format!("https://music.163.com/#/{kind}?id={id}"),
        cx,
    )
}
pub(super) fn collection(d: Div, open: Action, url: String, cx: &mut Context<Player>) -> Div {
    d.on_mouse_down(
        MouseButton::Right,
        cx.listener(move |p, e: &MouseDownEvent, w, cx| {
            cx.stop_propagation();
            let mut m = Popup::new(e.position);
            m.add(47, "打开", Command::Dispatch(open));
            if !url.is_empty() {
                m.link = url.clone();
                m.add(48, "复制链接", Command::Copy);
                m.add(30, "在浏览器中打开", Command::Browser);
            }
            m.show(p, w, cx);
        }),
    )
}
pub(super) fn folder(d: Div, index: usize, cx: &Context<Player>) -> Div {
    d.on_mouse_down(
        MouseButton::Right,
        cx.listener(move |p, e: &MouseDownEvent, w, cx| {
            cx.stop_propagation();
            let s = p.shell.as_ref().unwrap();
            let Some(path) = s.state.roots.get(index) else {
                return;
            };
            let mut m = Popup::new(e.position);
            m.folder = Some((index, path.clone()));
            m.add(
                37,
                "在文件夹中显示",
                if s.folders.get(path).is_some_and(Option::is_some) {
                    Command::Reveal
                } else {
                    Command::Disabled
                },
            );
            m.add(
                38,
                "重新扫描",
                if s.loading {
                    Command::Disabled
                } else {
                    Command::Dispatch(Action::Scan)
                },
            );
            let op = library::Op::Forget(index);
            m.add(
                80,
                if s.catalog.pending == Some(op) {
                    "确认移除文件夹"
                } else {
                    "移除文件夹"
                },
                if s.loading {
                    Command::Disabled
                } else {
                    Command::Dispatch(Action::Catalog(op))
                },
            );
            m.show(p, w, cx);
        }),
    )
}
pub(super) fn track(d: Div, i: usize, cloud_index: Option<usize>, cx: &mut Context<Player>) -> Div {
    track_trigger(d, i, cloud_index, MouseButton::Right, cx)
}
fn dots() -> Div {
    row()
        .size(px(32.))
        .flex_none()
        .justify_center()
        .gap(px(2.))
        .rounded_full()
        .cursor_pointer()
        .hover(|d| d.bg(rgba(0x9999aa25)))
        .children((0..3).map(|_| div().size(px(3.)).rounded_full().bg(rgb(0x96969f))))
}
pub(super) fn more(i: usize, cloud_index: Option<usize>, cx: &mut Context<Player>) -> Div {
    track_trigger(dots(), i, cloud_index, MouseButton::Left, cx)
}
pub(super) fn playlist(actions: Vec<(u8, &'static str, Action)>, cx: &mut Context<Player>) -> Div {
    dots().on_mouse_down(
        MouseButton::Left,
        cx.listener(move |p, e: &MouseDownEvent, w, cx| {
            cx.stop_propagation();
            let mut m = Popup::new(e.position);
            for &(icon, label, action) in &actions {
                m.add(icon, label, Command::Dispatch(action));
            }
            m.show(p, w, cx)
        }),
    )
}
fn track_trigger(
    d: Div,
    i: usize,
    cloud_index: Option<usize>,
    button: MouseButton,
    cx: &mut Context<Player>,
) -> Div {
    d.on_mouse_down(
        button,
        cx.listener(move |p, e: &MouseDownEvent, w, cx| {
            cx.stop_propagation();
            let s = p.shell.as_ref().unwrap();
            let Some(t) = (match cloud_index {
                Some(n) => s.cloud.tracks().into_iter().nth(n),
                None => p.item(i).cloned(),
            }) else {
                return;
            };
            let mut m = Popup::new(e.position);
            m.add(
                14,
                "播放",
                Command::Dispatch(cloud_index.map_or(Action::Play(i), Action::PlayCloud)),
            );
            if s.page != Page::Queue && s.adding.is_none() && s.batch.is_none() {
                m.add(43, "多选", Command::Select(i))
            }
            m.add(44, "下一首播放", Command::Queue(true));
            m.add(22, "添加到播放队列", Command::Queue(false));
            if s.page == Page::Recent && cloud_index.is_none() {
                m.add(
                    7,
                    if s.state.liked_url(&t.url) {
                        "取消喜欢"
                    } else {
                        "喜欢"
                    },
                    Command::Dispatch(Action::Like(i)),
                );
            }
            if s.page == Page::Lists && s.selected.is_some() {
                if i > 0 {
                    m.add(
                        25,
                        "上移",
                        Command::Dispatch(Action::Catalog(library::Op::Move(i))),
                    );
                }
                m.add(23, "从歌单移除", Command::Dispatch(Action::Remove(i)));
            }
            if cloud_index.is_some() {
                if let Ok(id) = t.id.parse() {
                    m.add(
                        34,
                        "评论",
                        Command::Dispatch(Action::Thread(comments::Op::Song(id))),
                    );
                    m.add(
                        30,
                        "在浏览器中打开",
                        Command::Dispatch(Action::OpenSong(id)),
                    );
                    if let Some(op) = s.cloud.remove_song(id) {
                        m.add(23, "从歌单移除", Command::Dispatch(Action::Manage(op)));
                    }
                }
            } else if matches!(
                t.source,
                neri_model::TrackSource::Netease | neri_model::TrackSource::Bilibili
            ) {
                m.add(
                    34,
                    "评论",
                    Command::Dispatch(Action::Thread(comments::Op::Track(i))),
                );
            }
            m.add(
                21,
                if s.state.heart_id(&t.url).is_some() {
                    "收藏到网易云歌单"
                } else {
                    "添加到歌单"
                },
                Command::Playlist,
            );
            m.add(45, "复制歌曲名", Command::Copy);
            if !t.artist.trim().is_empty() {
                m.add(46, "复制歌曲信息", Command::Info)
            }
            if t.source == neri_model::TrackSource::Local {
                m.add(37, "在文件夹中显示", Command::Reveal);
                if s.page == Page::Library
                    && let Some(&index) = s.visible.get(i)
                {
                    m.add(
                        79,
                        "编辑文件标签",
                        Command::Dispatch(Action::Tags(library::tags::Op::Open(index))),
                    );
                }
            }
            m.track = Some((i, cloud_index, t));
            m.show(p, w, cx);
        }),
    )
}
impl Player {
    pub(super) fn menu_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(m) = &mut self.shell.as_mut().unwrap().menu else {
            return false;
        };
        if m.exit.is_some() {
            return false;
        }
        let n = m.items.len();
        match key {
            "escape" | "tab" => m.close(),
            "up" => m.focus = Some(m.focus.map_or(n - 1, |i| (i + n - 1) % n)),
            "down" => m.focus = Some(m.focus.map_or(0, |i| (i + 1) % n)),
            "home" => m.focus = Some(0),
            "end" => m.focus = Some(n - 1),
            "enter" | "space" => {
                if let Some(i) = m.focus {
                    self.choose(i, cx)
                }
            }
            _ => {}
        }
        cx.notify();
        true
    }
    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let Some(m) = &mut s.menu else { return };
        if m.exit.is_some() {
            return;
        }
        let Some(item) = m.items.get(index) else {
            return;
        };
        let cmd = item.2;
        if matches!(cmd, Command::Disabled) {
            return;
        }
        m.close();
        cx.notify();
        if let Some((idx, path)) = &m.folder {
            if s.state.roots.get(*idx) != Some(path) {
                return;
            }
            if matches!(cmd, Command::Reveal) {
                cx.reveal_path(path);
                return;
            }
            if s.loading {
                return;
            }
        }
        let Some((i, cloud, t)) = m.track.clone() else {
            match cmd {
                Command::Dispatch(a) => self.act(a, cx),
                Command::Copy => cx.write_to_clipboard(ClipboardItem::new_string(m.link.clone())),
                Command::Browser => cx.open_url(&m.link),
                _ => {}
            }
            return;
        };
        // A refreshed page or a changed recent queue may reuse the same row.
        if let Some(n) = cloud {
            if s.cloud.song_key(i).as_ref() != Some(&t.url)
                || s.cloud.tracks().get(n).map(|r| &r.url) != Some(&t.url)
            {
                return;
            }
        } else if self.item(i).map(|r| &r.url) != Some(&t.url) {
            return;
        }
        let s = self.shell.as_mut().unwrap();
        match cmd {
            Command::Dispatch(a) => self.act(a, cx),
            Command::Select(i) => {
                self.act(Action::Batch(batch::Op::Begin), cx);
                self.act(Action::Batch(batch::Op::Toggle(i)), cx);
            }
            Command::Queue(next) => {
                if let Some(a) = &mut self.audio {
                    if s.resolving {
                        s.cancel_open()
                    }
                    a.queue.enqueue_group(vec![t], next);
                    s.resume.changed();
                    s.status = if next {
                        "已设为下一首"
                    } else {
                        "已加入播放队列"
                    }
                    .into();
                    self.refresh();
                } else {
                    self.play_set(vec![t], 0, false, cx)
                }
            }
            Command::Playlist => {
                if let Some(id) = s.state.heart_id(&t.url) {
                    s.show_picker(Some(id), vec![], false);
                    return;
                }
                if t.source != neri_model::TrackSource::Local {
                    s.remember(t.clone())
                }
                self.act(Action::Add(Some(i)), cx);
            }
            Command::Copy => cx.write_to_clipboard(ClipboardItem::new_string(t.title)),
            Command::Info => cx.write_to_clipboard(ClipboardItem::new_string(format!(
                "{} - {}",
                t.title, t.artist
            ))),
            Command::Reveal => cx.reveal_path(std::path::Path::new(&t.url)),
            Command::Browser | Command::Disabled => {}
        }
    }
}
pub(super) fn overlay(
    slot: &mut Option<Popup>,
    light: bool,
    w: &mut Window,
    cx: &mut Context<Player>,
) -> Option<Div> {
    let m = slot.as_mut()?;
    let leave = m.exit.is_some();
    let elapsed = m.exit.unwrap_or(m.start).elapsed().as_secs_f32();
    let t = (elapsed / if leave { 0.08 } else { 0.12 }).min(1.);
    if leave && t >= 1. {
        *slot = None;
        return None;
    }
    if t < 1. {
        w.request_animation_frame()
    }
    let a = chrome::ease(t, [0.25, 0.1, 0.25, 1.]);
    let alpha = if leave { 1. - a } else { a };
    let grow = if leave {
        alpha
    } else {
        chrome::ease(t, [0.05, 0.7, 0.1, 1.])
    };
    let zoom = 0.96 + 0.04 * grow;
    let (x, y, width, height) = m.rect(w.viewport_size());
    let x = px(x);
    let y = px(y - (1. - grow) * 4.);
    if !leave && t >= 1. && !m.capture && std::env::var_os("NERI_MENU_CAPTURE").is_some() {
        m.capture = true;
        if m.track.is_none() {
            assert_eq!(m.link, "https://space.bilibili.com/123/lists/7?type=season");
            assert!(x + px(width) <= w.viewport_size().width - px(8.));
            println!("PASS Bili collection URL and right edge clamp");
        }
        gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
        println!(
            "MENU_READY {} {}",
            f32::from(x + px(88.) - m.at.x),
            f32::from(y + px(90.) - m.at.y)
        );
    }
    let mut list = column()
        .id("menu-items")
        .size_full()
        .overflow_y_scroll()
        .p(px(5. * zoom));
    for (i, Item(icon, label, cmd, transition)) in m.items.iter_mut().enumerate() {
        let disabled = matches!(cmd, Command::Disabled);
        let fade = transition.sample(m.focus == Some(i), 120., [0.25, 0.1, 0.25, 1.], w);
        list = list.child(
            row()
                .id(("menu-item", i))
                .flex_none()
                .h(px(34. * zoom))
                .items_center()
                .rounded(px(8.))
                .px(px(10.))
                .gap(px(10.))
                .when(!disabled, |r| {
                    r.cursor_pointer()
                        .bg(rgba(0x9977ee00 | (fade * 44.) as u32))
                })
                .when(disabled, |r| r.opacity(0.4))
                .when(*icon == 80, |r| {
                    r.border_t_1()
                        .border_color(rgba(0x99999940))
                        .text_color(rgb(0xf57379))
                })
                .text_size(px(14. * zoom))
                .child(
                    div()
                        .w(px(24.))
                        .flex()
                        .justify_center()
                        .child(symbol(*icon, 19. * zoom)),
                )
                .child(*label)
                .on_hover(cx.listener(move |p, h: &bool, _, cx| {
                    if let Some(m) = &mut p.shell.as_mut().unwrap().menu {
                        if *h {
                            if i == 2 && m.capture {
                                println!("MENU_HOVER_NEXT")
                            }
                            m.focus = Some(i)
                        } else if m.focus == Some(i) {
                            m.focus = None
                        }
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| {
                        cx.stop_propagation();
                        p.choose(i, cx)
                    }),
                ),
        );
    }
    let panel = div()
        .absolute()
        .left(x)
        .top(y)
        .w(px(width * zoom))
        .h(px(height * zoom))
        .opacity(alpha)
        .rounded(px(14.))
        .shadow_lg()
        .overflow_hidden()
        .child(crate::live_glass(if light {
            0xfffaffd2
        } else {
            0x24212cd2
        }))
        .child(list);
    Some(
        div()
            .absolute()
            .inset_0()
            .size_full()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, _, _, cx| {
                    cx.stop_propagation();
                    p.menu_key("escape", cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|p, _, _, cx| {
                    cx.stop_propagation();
                    p.menu_key("escape", cx);
                }),
            )
            .child(panel),
    )
}
