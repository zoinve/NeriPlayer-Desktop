use super::Action::*;
use super::*;
use settings::Tab;
use std::{collections::VecDeque, fs, io::Write, time::Instant};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Options {
    pub direct: bool,
    pub proxy: String,
    pub doh: String,
    pub economy: bool,
    pub logging: bool,
    pub developer: bool,
    pub auto_update: bool,
    pub room: Option<[String; 2]>,
}
impl State {
    pub(crate) fn animate_background(&self) -> bool {
        self.dynamic && !self.system.economy && !self.prefs.lightweight
    }
}
const HOSTS: [(&str, &str); 3] = [
    ("网易云音乐", "music.163.com"),
    ("哔哩哔哩", "www.bilibili.com"),
    ("YouTube Music", "music.youtube.com"),
];
#[derive(Clone, Copy)]
pub(super) enum Op {
    Direct,
    Endpoint(bool, &'static str),
    Economy,
    Logging,
    Tap,
    Hide,
    CopyBuild,
    CopyVersion,
    CopyId,
    CopyTime,
    AutoUpdate,
    CheckUpdate,
    Section(usize),
    Test(usize),
    CopyLogs,
    ClearLogs,
    ClearCache,
    Refresh,
    OpenDir,
}
fn build_details() -> (String, String) {
    use sha2::{Digest, Sha256};
    let stamp = env!("NERI_BUILD_TIME");
    let time = chrono::DateTime::from_timestamp(stamp.parse().unwrap(), 0)
        .unwrap()
        .with_timezone(&chrono::Local);
    let hash = Sha256::digest(format!(
        "{stamp}-{}-{}-{}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    let id = uuid::Builder::from_custom_bytes(hash[..16].try_into().unwrap()).into_uuid();
    (id.to_string(), time.format("%Y-%m-%d %H:%M:%S").to_string())
}
fn build() -> String {
    let (id, time) = build_details();
    format!(
        "GPUI 0.3 · v{} · {} / {} · {}\nUUID: {id}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH,
        time
    )
}
fn report(dir: &std::path::Path, location: &str) {
    if fs::create_dir_all(dir).is_ok() {
        let now = chrono::Local::now();
        let _ = fs::write(
            dir.join(format!("panic-{}.txt", now.timestamp_millis())),
            format!(
                "{} · {} · {location}",
                now.format("%Y-%m-%d %H:%M:%S"),
                build()
            ),
        );
    }
}
#[derive(Default)]
struct Probe {
    pending: bool,
    result: String,
    ok: bool,
}
#[derive(Default)]
pub(super) struct Monitor {
    pub(super) storage: storage::Session,
    update: Option<String>,
    checking: bool,
    pub(super) level: usize,
    dir: Option<PathBuf>,
    logging: bool,
    logs: VecDeque<String>,
    crashes: Vec<String>,
    tab: usize,
    taps: u8,
    pub(super) expanded: bool,
    last: Option<Instant>,
    changed: Option<Instant>,
    results: [Probe; 3],
    probe: bool,
    verified: bool,
    mem: String,
    sample: Option<Instant>,
}
impl Monitor {
    pub(super) fn updates(&mut self, cx: &mut Context<Player>) {
        if self.checking {
            return;
        }
        self.checking = true;
        cx.spawn(async move|this,cx|{
            let result=cx.background_executor().spawn(async move{
                let rt=cloud::runtime().ok()?;
                rt.block_on(async{
                    let client=routing::http().user_agent("NeriPlayer-Native").timeout(Duration::from_secs(10)).build().ok()?;
                    let releases=client.get("https://api.github.com/repos/zoinve/NeriPlayer-Desktop/releases?per_page=30").send().await.ok()?.error_for_status().ok()?.json::<Vec<serde_json::Value>>().await.ok()?;
                    let version=|s:&str|->Option<[u32;3]>{s.trim_start_matches('v').split('.').map(str::parse).collect::<Result<Vec<_>,_>>().ok()?.try_into().ok()};
                    let latest=releases.iter().filter(|r|r["draft"]!=true&&r["prerelease"]!=true)
                        .filter_map(|r|r["assets"].as_array()).flatten().filter_map(|a|{
                            let name=a["name"].as_str()?;
                            let v=name.strip_prefix("NeriPlayer-Native-")?.strip_suffix(".zip")?.split_once("-win-x64-")?.0;
                            version(v)
                        }).max();
                    Some(match latest{
                        None=>"尚未发现原生版发布包".to_string(),
                        Some([a,b,c]) if [a,b,c]>version(env!("CARGO_PKG_VERSION"))?=>format!("发现原生版 v{a}.{b}.{c}，点击查看发布页"),
                        _=>"已是最新发布版本".into(),
                    })
                })
            }).await;
            let _=this.update(cx,|p,cx|{
                let m=&mut p.shell.as_mut().unwrap().diagnostics;
                m.checking=false;
                m.update=Some(result.unwrap_or_else(||"检查失败，请稍后重试".into()));
                cx.notify()
            });
        }).detach()
    }
    pub(super) fn reset_network(&mut self) {
        self.results = Default::default();
    }
    pub fn new(opts: &Options, smoke: bool) -> Self {
        opts.apply_route(smoke);
        let dir = if smoke {
            std::env::var_os("NERI_DRAG_TEST").map(PathBuf::from)
        } else {
            state_file().and_then(|p| p.parent().map(PathBuf::from))
        }
        .map(|p| p.join("diagnostics"));
        if !smoke && let Some(path) = dir.clone() {
            let old = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                // Panic payloads can contain request URLs, user data, or tokens.
                if let Some(loc) = info.location() {
                    let file = loc.file().rsplit(['/', '\\']).next().unwrap_or("unknown");
                    report(&path, &format!("{file}:{}", loc.line()));
                }
                old(info)
            }));
        }
        let mut m = Self {
            dir,
            logging: opts.logging,
            ..Default::default()
        };
        m.record(build());
        m
    }
    pub fn record(&mut self, event: String) {
        self.record_at(1, event)
    }
    fn record_at(&mut self, severity: usize, event: String) {
        let line = format!("{}  {event}", chrono::Local::now().format("%H:%M:%S"));
        if self.logging
            && severity >= self.level
            && let Some(dir) = &self.dir
        {
            let write = || -> std::io::Result<()> {
                fs::create_dir_all(dir)?;
                let path = dir.join("client.log");
                if path.metadata().is_ok_and(|m| m.len() >= 1024 * 1024) {
                    fs::rename(&path, dir.join("previous.log"))?
                }
                writeln!(
                    fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(path)?,
                    "{line}"
                )
            };
            if write().is_err() {
                self.logs.push_front("日志文件写入失败".into())
            }
        }
        self.logs.push_front(line);
        self.logs.truncate(200);
    }
    fn refresh(&mut self) {
        self.crashes.clear();
        let Some(dir) = &self.dir else { return };
        let mut paths: Vec<_> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| {
                let name = f.file_name();
                let name = name.to_string_lossy();
                name.starts_with("panic-")
                    && name.ends_with(".txt")
                    && f.file_type().is_ok_and(|t| t.is_file())
                    && f.metadata().is_ok_and(|m| m.len() < 2048)
            })
            .map(|f| f.path())
            .collect();
        paths.sort();
        self.crashes = paths
            .iter()
            .rev()
            .take(50)
            .filter_map(|p| fs::read_to_string(p).ok())
            .collect();
    }
    fn test(&mut self, i: usize, smoke: bool, cx: &mut Context<Player>) {
        if self.results[i].pending {
            return;
        }
        self.results[i] = Probe {
            pending: true,
            ..Default::default()
        };
        let url = if smoke && std::env::var_os("NERI_DEBUG_ONLINE").is_none() {
            format!(
                "http://127.0.0.1:{}/probe/{i}",
                std::env::var("NERI_TEST_PORT").unwrap()
            )
        } else {
            format!("https://{}/", HOSTS[i].1)
        };
        let generation = neri_platform::api::network::generation();
        cx.spawn(async move |this, cx| {
            let (ok, result) = cx
                .background_executor()
                .spawn(async move {
                    let at = Instant::now();
                    let run = || -> Result<_, String> {
                        let client = routing::transport(HOSTS[i].1, 7, |b| {
                            b.redirect(reqwest::redirect::Policy::none())
                        })?;
                        cloud::runtime()?
                            .block_on(client.send(|c| c.get(&url)))
                            .map(|r| r.status())
                            .map_err(|e| {
                                if e.is_timeout() {
                                    "超时".into()
                                } else {
                                    "连接失败".into()
                                }
                            })
                    };
                    let (ok, text) = match run() {
                        Ok(code) => (
                            code.is_success() || code.is_redirection(),
                            format!("HTTP {}", code.as_u16()),
                        ),
                        Err(e) => (false, e),
                    };
                    (ok, format!("{text} · {} ms", at.elapsed().as_millis()))
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                if generation != neri_platform::api::network::generation() {
                    return;
                }
                let m = &mut p.shell.as_mut().unwrap().diagnostics;
                m.record_at(if ok { 0 } else { 2 }, format!("{} · {result}", HOSTS[i].0));
                m.results[i] = Probe {
                    ok,
                    result,
                    pending: false,
                };
                cx.notify();
            });
        })
        .detach();
    }
}
impl Player {
    pub(super) fn system_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let m = &mut s.diagnostics;
        let prefs = &mut s.state.system;
        match op {
            Op::AutoUpdate => prefs.auto_update = !prefs.auto_update,
            Op::CheckUpdate => return m.updates(cx),
            Op::Tap => {
                m.expanded = !m.expanded;
                cx.notify();
                if prefs.developer {
                    return;
                }
                if m.last.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
                    m.taps = 0
                }
                m.last = Some(Instant::now());
                m.taps += 1;
                if m.taps < 7 {
                    return;
                }
                m.taps = 0;
                prefs.developer = true;
                m.record("开发者模式已开启".into());
            }
            Op::Hide => {
                prefs.developer = false;
                s.save();
                return self.act(Preferences(Tab::About), cx);
            }
            Op::Direct => {
                if !s.smoke || !prefs.proxy.is_empty() {
                    return;
                }
                prefs.direct = !prefs.direct;
                m.record(format!("HTTP 直连 · {}", prefs.direct));
                s.route_changed();
                return;
            }
            Op::Endpoint(proxy, value) => {
                s.change_endpoint(proxy, value);
                return;
            }
            Op::Economy => prefs.economy = !prefs.economy,
            Op::Logging => {
                prefs.logging = !prefs.logging;
                m.logging = prefs.logging;
                m.record(format!("文件日志 · {}", prefs.logging))
            }
            Op::CopyBuild | Op::CopyLogs | Op::CopyVersion | Op::CopyId | Op::CopyTime => {
                let value = match op {
                    Op::CopyVersion => env!("CARGO_PKG_VERSION").to_owned(),
                    Op::CopyId => build_details().0,
                    Op::CopyTime => build_details().1,
                    Op::CopyBuild => build(),
                    _ => m.logs.iter().cloned().collect::<Vec<_>>().join("\n"),
                };
                cx.write_to_clipboard(ClipboardItem::new_string(value));
                return;
            }
            Op::ClearLogs => {
                m.logs.clear();
                return;
            }
            Op::Refresh => {
                m.refresh();
                return;
            }
            Op::OpenDir => {
                if let Some(path) = &m.dir
                    && fs::create_dir_all(path).is_ok()
                {
                    cx.reveal_path(path);
                } else {
                    s.status = "无法打开日志目录".into()
                }
                return;
            }
            Op::ClearCache => {
                s.home.browse.clear_cache();
                if !s.smoke {
                    crate::artwork::disk::trim(0)
                }
                m.record("释放首页封面缓存".into());
                return;
            }
            Op::Section(i) => {
                m.tab = i;
                m.changed = Some(Instant::now());
                if i == 3 {
                    m.refresh()
                }
                return;
            }
            Op::Test(index) => {
                for i in 0..3 {
                    if index == 3 || index == i {
                        m.test(i, s.smoke, cx)
                    }
                }
                return;
            }
        }
        s.save()
    }
}
impl Shell {
    pub(super) fn system_card(&self, icon: u8, title: &str, desc: String, controls: Div) -> Div {
        // preferences_view emits the generic Together rows before system_view.
        // The grouped panel below owns those controls, including reset confirmation.
        if self.settings.tab == Tab::Together && icon == 11 {
            return div().hidden();
        }
        row()
            .gap_3()
            .min_h(px(72.))
            .px_4()
            .py_3()
            .rounded(px(16.))
            .when(!self.state.has_glass(), |d| d.bg(rgb(self.state.card())))
            .children(self.state.glass_layer(16.))
            .child(symbol(icon, 22.).text_color(rgb(self.state.accent())))
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(div().truncate().child(preferences::tr(title.to_owned())))
                    .child(
                        div()
                            .text_size(px(13.))
                            .opacity(0.68)
                            .child(preferences::tr(desc)),
                    ),
            )
            .child(controls.flex_none())
    }
    fn network_view(&self, cx: &mut Context<Player>) -> Div {
        let mut root = column().gap_3().child(
            row()
                .child("平台连通性")
                .child(div().flex_1())
                .child(button("全部测试", true, System(Op::Test(3)), cx)),
        );
        for (i, (name, host)) in HOSTS.iter().enumerate() {
            let p = &self.diagnostics.results[i];
            let status = if p.pending {
                "检测中…"
            } else if p.result.is_empty() {
                "未测试"
            } else {
                &p.result
            };
            root = root.child(
                self.system_card(
                    [1, 2, 14][i],
                    name,
                    host.to_string(),
                    row()
                        .child(
                            div()
                                .text_sm()
                                .when(!p.result.is_empty(), |d| {
                                    d.text_color(rgb(if p.ok { 0x399c7c } else { 0xd66b60 }))
                                })
                                .child(status.to_owned()),
                        )
                        .child(button("测试", false, System(Op::Test(i)), cx)),
                ),
            );
        }
        root
    }
    fn together_settings(&self, cx: &Context<Player>) -> Div {
        use preferences::Edit::{MemberControl, PauseChanges, ResetIdentity, ShareLinks};
        let prefs = &self.state.prefs;
        let accent = self.state.accent();
        let line = rgba(0x9999aa30);
        let group = |label: &'static str, cards: Div| {
            column()
                .flex_none()
                .gap_2()
                .child(
                    div()
                        .px_1()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .opacity(0.75)
                        .child(preferences::tr(label)),
                )
                .child(
                    column()
                        .rounded(px(16.))
                        .border_1()
                        .border_color(line)
                        .overflow_hidden()
                        .when(!self.state.has_glass(), |d| d.bg(rgb(self.state.card())))
                        .children(self.state.glass_layer(16.))
                        .child(cards),
                )
        };
        let item = |icon, label: &'static str, control: Div| {
            row()
                .min_h(px(64.))
                .px(px(18.))
                .gap(px(14.))
                .child(symbol(icon, 22.).text_color(rgb(accent)))
                .child(div().flex_1().min_w_0().child(preferences::tr(label)))
                .child(control)
        };
        let interactive = |label: &'static str, card: Div, action: Action| {
            card.id(SharedString::from(format!("together-{label}")))
                .cursor_pointer()
                .hover(move |d| d.bg(rgba(accent << 8 | 0x0c)))
                .active(move |d| d.bg(rgba(accent << 8 | 0x18)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| p.act(action, cx)),
                )
        };
        let field = |i: usize, icon, label, width| {
            let value = div()
                .w(px(width))
                .max_w(relative(0.62))
                .min_w_0()
                .px_3()
                .py_2()
                .rounded(px(10.))
                .border_1()
                .border_color(line)
                .bg(rgba(0x9999aa12))
                .text_size(px(13.))
                .truncate()
                .hover(move |d| d.border_color(rgb(accent)))
                .child(self.room.fields[i].clone());
            interactive(label, item(icon, label, value), Edit(input::Kind::Room(i)))
        };
        let mut room = column();
        for (icon, title, on, edit) in [
            (20, "允许听众控制", prefs.member_control, MemberControl),
            (25, "成员变动自动暂停", prefs.pause_changes, PauseChanges),
            (54, "下发音频直链", prefs.share_links, ShareLinks),
        ] {
            let switch = row().flex_none().child(settings::Switch(title.into(), on));
            room = room.child(
                interactive(title, item(icon, title, switch), Preference(edit))
                    .border_b_1()
                    .border_color(line),
            );
        }
        let busy = self.room.in_session();
        let reset = row()
            .flex_none()
            .h(px(32.))
            .px_3()
            .rounded_full()
            .text_size(px(13.))
            .text_color(rgb(0xd65a55))
            .border_1()
            .border_color(rgba(0xd65a5555))
            .child(preferences::tr("重置"))
            .when(busy, |d| d.opacity(0.45))
            .when(!busy, |d| {
                d.cursor_pointer()
                    .hover(|d| d.bg(rgba(0xd65a551a)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, win, cx| {
                            let answer = win.prompt(
                                gpui::PromptLevel::Warning,
                                "确认重置身份",
                                Some("重置后会生成新的 UUID，当前昵称不会被清除。"),
                                &[
                                    gpui::PromptButton::cancel("取消"),
                                    gpui::PromptButton::ok("重置"),
                                ],
                                cx,
                            );
                            cx.spawn(async move |this, cx| {
                                if matches!(answer.await, Ok(1)) {
                                    let _ = this.update(cx, |p, cx| {
                                        if p.shell.as_ref().is_some_and(|s| !s.room.in_session()) {
                                            p.act(Preference(ResetIdentity), cx);
                                        }
                                    });
                                }
                            })
                            .detach();
                        }),
                    )
            });
        room = room.child(
            row()
                .min_h(px(72.))
                .px(px(18.))
                .gap(px(14.))
                .child(symbol(8, 22.).text_color(rgb(accent)))
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(preferences::tr("重置身份"))
                        .child(
                            div()
                                .text_size(px(13.))
                                .opacity(0.68)
                                .child(preferences::tr(if busy {
                                    "请先离开当前房间再重置身份"
                                } else {
                                    "重新生成 UUID，当前昵称保持不变"
                                })),
                        ),
                )
                .child(reset),
        );
        column()
            .gap_4()
            .child(group(
                "服务器",
                div().child(field(0, 54, "服务器地址", 280.)),
            ))
            .child(group("身份", div().child(field(1, 36, "昵称", 140.))))
            .child(group("房间行为", room))
            .child(
                div()
                    .px_1()
                    .text_size(px(12.))
                    .opacity(0.68)
                    .child("以上开关在新建房间时生效。本机仅发布平台曲目标识。"),
            )
    }

    pub(super) fn system_view(&self, cx: &mut Context<Player>) -> Div {
        let m = &self.diagnostics;
        let root = column().gap_3();
        match self.settings.tab {
            Tab::Network => root.child(self.route_view(cx)).child(self.network_view(cx)),
            Tab::Together => self.together_settings(cx),
            Tab::Storage => self.storage_details(cx),
            Tab::Performance => root.child(self.system_card(
                29,
                "诊断目录",
                "原生客户端日志和崩溃记录".into(),
                button("打开目录", false, System(Op::OpenDir), cx),
            )),
            Tab::About => {
                let dev = self.state.system.developer;
                let note = if m.taps >= 4 && m.last.is_some_and(|t| t.elapsed().as_secs() < 3) {
                    format!("再点击 {} 次开启开发者模式", 7 - m.taps)
                } else {
                    format!("版本 v{} · GPUI", env!("CARGO_PKG_VERSION"))
                };
                let (id, time) = build_details();
                let copy = |op| {
                    row()
                        .id((
                            "about-copy",
                            match op {
                                Op::CopyId => 1usize,
                                Op::CopyTime => 2,
                                _ => 0,
                            },
                        ))
                        .size(px(32.))
                        .rounded_full()
                        .justify_center()
                        .opacity(0.55)
                        .hover(|d| d.opacity(1.).bg(rgba(self.state.accent() << 8 | 0x18)))
                        .cursor_pointer()
                        .child(symbol(45, 18.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| {
                                cx.stop_propagation();
                                p.act(System(op), cx)
                            }),
                        )
                };
                let mut title = row()
                    .gap_3()
                    .min_h(px(72.))
                    .px_4()
                    .rounded(px(16.))
                    .when(!self.state.has_glass(), |d| d.bg(rgb(self.state.card())))
                    .children(self.state.glass_layer(16.))
                    .child(
                        img(appearance::logo(self.state.appearance.icon_index()))
                            .size(px(24.))
                            .rounded(px(4.)),
                    )
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(if dev {
                                "NeriPlayer Desktop (dev)"
                            } else {
                                "NeriPlayer Desktop"
                            }))
                            .child(div().text_size(px(13.)).opacity(0.68).child(note)),
                    )
                    .child(copy(Op::CopyVersion))
                    .child(symbol(if m.expanded { 31 } else { 35 }, 20.).opacity(0.35))
                    .relative()
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| p.act(System(Op::Tap), cx)),
                    );
                if m.probe {
                    title = title
                        .child(
                            canvas(
                                |_, _, _| (),
                                |b: Bounds<Pixels>, _, _, _| {
                                    println!(
                                        "DRAG_READY {} {}",
                                        f32::from(b.origin.x) + 36.,
                                        f32::from(b.origin.y) + 30.
                                    )
                                },
                            )
                            .absolute()
                            .inset_0()
                            .size_full(),
                        )
                        .on_mouse_move(|_, _, _| println!("DRAG_HOVER"));
                }
                root.child(div().text_size(px(13.)).opacity(0.7).child("构建信息"))
                    .child(
                        column().flex_none().child(title).child(settings::Reveal(
                            "about-build",
                            m.expanded,
                            vec![
                                (47, "构建 UUID", id, Op::CopyId),
                                (78, "构建时间", time, Op::CopyTime),
                            ]
                            .into_iter()
                            .map(|(icon, name, value, op)| {
                                self.system_card(icon, name, value, div().child(copy(op)))
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, _, cx| p.act(System(op), cx)),
                                    )
                            })
                            .collect(),
                        )),
                    )
                    .child(
                        self.system_card(
                            30,
                            "软件更新",
                            if m.checking {
                                "正在检查…".into()
                            } else {
                                m.update.clone().unwrap_or_else(|| {
                                    format!(
                                        "{} {} · 原生版发布渠道",
                                        std::env::consts::OS,
                                        std::env::consts::ARCH
                                    )
                                })
                            },
                            row()
                                .child(button("检查更新", false, System(Op::CheckUpdate), cx))
                                .child(div().cursor_pointer().child("发布页").on_mouse_down(
                                    MouseButton::Left,
                                    |_, _, cx| {
                                        cx.open_url(
                                            "https://github.com/zoinve/NeriPlayer-Desktop/releases",
                                        )
                                    },
                                )),
                        ),
                    )
                    .child(self.system_card(
                        11,
                        "自动检查更新",
                        "启动时检查原生版发布信息".into(),
                        settings::toggle(
                            "自动检查更新",
                            self.state.system.auto_update,
                            System(Op::AutoUpdate),
                            cx,
                        ),
                    ))
                    .children(
                        [
                            ("GitHub", "https://github.com/cwuom/NeriPlayer-Desktop"),
                            ("FFmpeg", "https://ffmpeg.org/legal.html"),
                        ]
                        .into_iter()
                        .map(|(name, url)| {
                            self.system_card(30, name, url.into(), symbol(41, 20.))
                                .cursor_pointer()
                                .on_mouse_down(MouseButton::Left, move |_, _, cx| cx.open_url(url))
                        }),
                    )
                    .when(dev, |d| {
                        d.child(self.system_card(
                            39,
                            "调试",
                            "运行状态、网络与诊断记录".into(),
                            button("打开", true, Go(Page::Debug), cx),
                        ))
                    })
            }
            _ => root,
        }
    }
    pub(super) fn debug_view(
        &mut self,
        uptime: Duration,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Div {
        let m = &mut self.diagnostics;
        if m.tab == 0 {
            if m.sample
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
            {
                m.sample = Some(Instant::now());
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let _ = this.update(cx, |_, cx| cx.notify());
                })
                .detach();
                m.mem = fs::read_to_string("/proc/self/status")
                    .ok()
                    .and_then(|s| {
                        s.lines().find_map(|l| {
                            l.strip_prefix("VmRSS:")?
                                .split_whitespace()
                                .next()?
                                .parse::<u64>()
                                .ok()
                        })
                    })
                    .map_or_else(|| "不可用".into(), |kb| format!("{} MiB", kb / 1024));
            }
        }
        let t = m
            .changed
            .map_or(1., |at| (at.elapsed().as_secs_f32() / 0.26).min(1.));
        if t < 1. {
            win.request_animation_frame()
        }
        let m = &self.diagnostics;
        let f = chrome::ease(t, [0.2, 0., 0., 1.]);
        let content = column().gap_3().pt(px(12. * (1. - f))).opacity(f);
        let content = match m.tab {
            0 => content
                .child(self.system_card(
                    47,
                    "构建信息",
                    build(),
                    button("复制", false, System(Op::CopyBuild), cx),
                ))
                .child(self.system_card(
                    9,
                    "运行状态",
                    format!(
                        "运行 {} 分 {} 秒 · 常驻内存 {}",
                        uptime.as_secs() / 60,
                        uptime.as_secs() % 60,
                        m.mem
                    ),
                    div(),
                ))
                .child(self.system_card(
                    5,
                    "媒体库",
                    format!(
                        "{} 首 · {} 个本地歌单 · 网易云{}",
                        self.tracks.len(),
                        self.state.lists.len(),
                        if self.cloud.signed_in() {
                            "已登录"
                        } else {
                            "未登录"
                        }
                    ),
                    div(),
                )),
            1 => content.child(self.network_view(cx)),
            2 => content
                .child(
                    row()
                        .child(format!("最近 {} 条", m.logs.len()))
                        .child(button("复制", false, System(Op::CopyLogs), cx))
                        .child(button("清空视图", false, System(Op::ClearLogs), cx)),
                )
                .children(m.logs.iter().map(|l| div().text_sm().child(l.clone()))),
            3 => content
                .child(
                    row()
                        .child(format!("{} 条原生崩溃记录", m.crashes.len()))
                        .child(button("刷新", false, System(Op::Refresh), cx)),
                )
                .children(m.crashes.iter().map(|l| div().text_sm().child(l.clone()))),
            _ => content.child(self.system_card(
                36,
                "房间连接",
                self.room.diagnostics(),
                button("房间设置", false, Preferences(Tab::Together), cx),
            )),
        };
        column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .p_8()
            .gap_5()
            .child(
                row()
                    .child(icon_button(42, false, Preferences(Tab::About), cx))
                    .child(
                        div()
                            .text_size(px(28.))
                            .font_weight(FontWeight::BOLD)
                            .child("调试"),
                    )
                    .child(div().flex_1())
                    .child(button("隐藏开发者模式", false, System(Op::Hide), cx)),
            )
            .child(
                row().id("debug-tabs").overflow_x_scroll().children(
                    ["概览", "网络", "日志", "崩溃记录", "一起听"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, n)| {
                            button(n, m.tab == i, System(Op::Section(i)), cx).flex_none()
                        }),
                ),
            )
            .child(
                div()
                    .id(("debug-panel", m.tab))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(content),
            )
    }
}
impl Player {
    pub(super) fn verify_system(&mut self, cx: &mut Context<Self>) {
        for (key, tab) in [
            ("房间身份", Tab::Together),
            ("下载目录", Tab::Downloads),
            ("缩略图", Tab::Storage),
            ("系统代理", Tab::Network),
            ("低性能", Tab::Performance),
            ("开发者", Tab::About),
        ] {
            assert!(settings::results(key).next().unwrap().0 == tab);
            self.act(Preferences(tab), cx);
        }
        self.act(System(Op::Logging), cx);
        self.act(System(Op::Economy), cx);
        self.act(System(Op::Direct), cx);
        self.act(Files(downloads::Op::Parallel(3)), cx);
        self.act(Edit(input::Kind::Room(1)), cx);
        self.shell.as_mut().unwrap().field.value = "MateBook".into();
        self.act(Submit, cx);
        let s = self.shell.as_mut().unwrap();
        assert!(!s.state.animate_background() && s.state.dynamic && routing::direct());
        assert_eq!(s.state.system.room.as_ref().unwrap()[1], "MateBook");
        report(s.diagnostics.dir.as_ref().unwrap(), "fixture.rs:24");
        self.act(System(Op::Section(3)), cx);
        assert_eq!(self.shell.as_ref().unwrap().diagnostics.crashes.len(), 1);
        self.act(System(Op::Section(0)), cx);
        self.act(Go(Page::Debug), cx);
        assert!(self.shell.as_ref().unwrap().page == Page::Settings);
        println!(
            "PASS six searchable settings, nickname, direct requests, static background, isolated panic report and locked debug route"
        );
    }
    pub(super) fn system_ready(&mut self, cx: &mut Context<Self>) -> bool {
        let s = self.shell.as_mut().unwrap();
        let m = &mut s.diagnostics;
        if m.verified {
            return true;
        }
        if s.page == Page::Settings {
            if s.state.system.developer {
                self.act(Go(Page::Debug), cx);
                return false;
            }
            m.probe = true;
            return false;
        }
        assert!(s.page == Page::Debug && s.state.system.developer);
        if m.tab == 0 {
            if m.sample.is_none() {
                return false;
            }
            assert!(m.mem.ends_with("MiB"));
            self.act(System(Op::Section(1)), cx);
            self.act(System(Op::Test(3)), cx);
            return false;
        }
        if m.results.iter().any(|p| p.pending)
            || m.changed.is_some_and(|t| t.elapsed().as_millis() < 320)
        {
            return false;
        }
        if std::env::var_os("NERI_DEBUG_ONLINE").is_none() {
            assert_eq!(m.results.each_ref().map(|p| p.ok), [true, false, true]);
        }
        println!(
            "PASS Wayland developer unlock, live RSS, three HTTP probes {:?}",
            m.results.each_ref().map(|p| &p.result)
        );
        m.verified = true;
        if let Ok(mode) = std::env::var("NERI_SYSTEM_TAB") {
            let tab = match mode.as_str() {
                "downloads" => Tab::Downloads,
                "storage" => Tab::Storage,
                "about" => Tab::About,
                "network" => Tab::Network,
                "room" => Tab::Together,
                _ => Tab::Performance,
            };
            self.act(Preferences(tab), cx);
            return false;
        }
        true
    }
}
