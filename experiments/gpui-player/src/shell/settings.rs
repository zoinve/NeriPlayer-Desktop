use super::Action::*;
use super::*;
use std::time::Instant;

#[derive(gpui::IntoElement)]
pub(super) struct Switch(pub SharedString, pub bool);

impl gpui::RenderOnce for Switch {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let motion = win.use_keyed_state(self.0, cx, |_, _| {
            std::cell::RefCell::new(chrome::Transition::default())
        });
        let a = motion
            .read(cx)
            .borrow_mut()
            .sample(self.1, 180., [0.2, 0., 0., 1.], win);
        let (accent, ink) = appearance::button_colors(cx);
        div()
            .flex_none()
            .relative()
            .w(px(48.))
            .h(px(28.))
            .rounded_full()
            .bg(rgb(if ink == 0xffffff { 0xdad9df } else { 0x54535e }))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .bg(rgb(accent))
                    .opacity(a),
            )
            .child(
                div()
                    .absolute()
                    .left(px(6. + 17. * a))
                    .top(px(6. - 3. * a))
                    .size(px(16. + 6. * a))
                    .rounded_full()
                    .bg(rgb(appearance::mix(0xffffff, ink, a)))
                    .shadow_sm(),
            )
    }
}

pub(super) fn toggle(
    key: impl Into<SharedString>,
    on: bool,
    action: super::Action,
    cx: &Context<super::Player>,
) -> Div {
    row()
        .flex_none()
        .h(px(34.))
        .cursor_pointer()
        .child(Switch(key.into(), on))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |p, _, _, cx| p.act(action, cx)),
        )
}

pub(super) fn labeled(
    label: &'static str,
    on: bool,
    action: super::Action,
    cx: &Context<super::Player>,
) -> Div {
    row()
        .gap_2()
        .flex_none()
        .child(preferences::tr(label))
        .child(toggle(label, on, action, cx))
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Tab {
    #[default]
    General,
    Home,
    Keys,
    Mods,
    Appearance,
    Player,
    Lyrics,
    Desktop,
    Playback,
    Quality,
    Audio,
    Effects,
    Vocal,
    Accounts,
    Local,
    Backup,
    Together,
    Downloads,
    Storage,
    Network,
    Performance,
    About,
}
#[derive(Clone, Copy)]
pub(super) enum Element {
    Info(usize),
    Disc(bool),
    Badge,
    Title,
    Dock,
}
use Tab::{Accounts, Audio, Backup, Desktop, General, Local, Lyrics, Playback, Vocal};
const TABS: [(Tab, u8, &str, &str); 22] = [
    (General, 11, "常规", "应用设置与偏好"),
    (
        Tab::Home,
        0,
        "首页与内容",
        "首页栏目、媒体库与探索页搜索历史",
    ),
    (Tab::Keys, 53, "快捷键", "应用内与系统全局快捷键"),
    (Tab::Mods, 52, "模组", "管理脚本、权限与模组页面"),
    (Tab::Appearance, 63, "外观", "主题、配色、显示与背景图片"),
    (
        Tab::Player,
        14,
        "正在播放",
        "自定义播放页上的信息和操作按钮",
    ),
    (Lyrics, 32, "歌词", "歌词显示、排版与时间校准"),
    (Desktop, 33, "桌面歌词", "窗口布局、配色和逐字高亮"),
    (Playback, 1, "播放与音效", "播放速度、定时暂停与均衡器"),
    (Tab::Quality, 28, "音质", "各平台的默认播放音质"),
    (Audio, 19, "音频输出", "选择输出设备与播放方式"),
    (Tab::Effects, 39, "音效", "设备预设、均衡器与动态处理"),
    (Vocal, 39, "卡拉 OK", "人声分离模型与混音"),
    (Accounts, 36, "账号", "登录凭据与听歌记录"),
    (Local, 37, "本地音乐", "添加和管理音乐来源"),
    (Backup, 28, "备份与恢复", "迁移音乐库或预览远程备份"),
    (Tab::Together, 36, "一起听", "服务器与房间身份"),
    (Tab::Downloads, 4, "下载", "任务、并发数和保存目录"),
    (Tab::Storage, 29, "存储", "缓存与本地文件占用"),
    (Tab::Network, 54, "网络", "连接方式和平台连通性"),
    (Tab::Performance, 49, "性能", "渲染与诊断日志"),
    (Tab::About, 47, "关于", "版本信息与项目链接"),
];
const TERMS: [&str; 22] = [
    "应用 偏好 语言 默认启动页面 关闭到托盘 自动启动 开机自启 启动到托盘 轻量模式",
    "首页栏目 调整顺序 显示 隐藏 雷达 继续收听 热力 榜单 推荐歌单 搜索历史 国际化 YouTube Music 今日精选 为你推荐",
    "键盘 鼠标 侧键 录制 热键 绑定 快进 快退 静音 音量 播放 暂停 上一首 下一首",
    "mod 安装 脚本 来源 权限 音源 扩展 包",
    "浅色 深色 跟随系统 强调色 封面取色 背景偏色 强度 文字大小 应用字体 界面缩放 壁纸 模糊 不透明度 暗化 应用图标 托盘 增强毛玻璃 半径 glass blur",
    "封面样式 黑胶 唱片 卡片 音源徽标 正在播放标题 底部工具栏 动态背景 封面模糊背景 背景暗化 音频律动 音质切换 音频信息 格式 码率 声道 采样率 位深",
    "歌词字体 歌词字号 行距 翻译字号 注音 逐字高亮 居中对齐 歌词模糊 强度 偏移 匹配 导入 高级歌词动画 长音动画触发时长 默认歌词源",
    "桌面歌词 双句 配色 注音 翻译 字体 字重 字距 最大宽度 副行字号 描边 阴影模糊 发光 背景 不透明度",
    "倍速 定时关闭 均衡器 音效 双击播放 上一首重新播放 记住进度 播放模式 长音频 淡入 淡出 切歌交叉淡化 B站 SponsorBlock 赞助片段 歌曲情绪 分析来源 节拍",
    "网易云音乐 无损 Hi-Res YouTube Music Bilibili 哔哩哔哩 节省流量 本地音频兜底",
    "音频设备 独占输出 采样率 多声道动态范围压缩",
    "音效 DSP 预设 均衡器 参数均衡器 低音 高频 立体声 混响 压缩 限幅 扬声器",
    "人声 伴奏 分离 模型 卡拉 OK",
    "网易云音乐 记住登录 同步听歌记录 YouTube Music 内容语言 地区 隐藏露骨内容 音乐视频",
    "本地文件 文件夹 重新扫描 来源",
    "迁移 导出 导入 GitHub WebDAV 备份 恢复 配置 设置",
    "昵称 地址 邀请 成员控制 自动暂停 分享音频链接 重置身份",
    "下载管理 下载目录 取消 并行 下载音质 跟随播放 格式 元数据 内嵌歌词",
    "空间 清理 缩略图 封面",
    "绕过系统代理 自定义代理 GitHub代理 HTTP SOCKS5 DNS DoH Cloudflare Google Quad9 AdGuard 连接测试",
    "低性能模式 写入文件 日志",
    "开发者 调试 崩溃 GitHub FFmpeg 软件更新 自动检查 构建时间 UUID",
];
pub(super) fn results(q: &str) -> impl Iterator<Item = (Tab, String)> {
    let words = q.to_lowercase();
    TABS.into_iter().filter_map(move |(tab, _, name, desc)| {
        let terms = TERMS[tab as usize];
        let tr = |s: &str| preferences::tr(s.to_owned());
        let title = tr(name);
        let mut haystack = format!("{name} {desc} {terms} {title} {}", tr(desc));
        for term in terms.split_whitespace() {
            haystack.push(' ');
            haystack.push_str(&tr(term));
        }
        let haystack = haystack.to_lowercase();
        let matches = |s: &str| s.to_lowercase().contains(words.trim());
        words
            .split_whitespace()
            .all(|w| haystack.contains(w))
            .then(|| {
                let label = terms
                    .split_whitespace()
                    .find(|v| matches(v) || matches(&tr(v)))
                    .unwrap_or(name);
                (
                    tab,
                    if label == name || tr(label) == title {
                        title.to_string()
                    } else {
                        format!("{title} · {}", tr(label))
                    },
                )
            })
    })
}
#[derive(Default)]
pub(super) struct Panel {
    pub layout: home::layout::Motion,
    pub tab: Tab,
    changed: Option<Instant>,
    nav_scroll: ScrollHandle,
    nav_target: Option<(Tab, bool, bool)>,
    pub(super) test_scroll: Option<ScrollHandle>,
}
impl Panel {
    pub fn settled(&self) -> bool {
        self.changed.is_none_or(|i| i.elapsed().as_millis() >= 320)
    }
    pub fn select(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.changed = Some(Instant::now());
        }
    }
    pub fn view(
        &mut self,
        s: &State,
        field: &input::Field,
        focus: FocusHandle,
        extra: Div,
        width: f32,
        win: &mut Window,
        cx: &mut Context<super::Player>,
    ) -> Div {
        let accent = s.accent();
        let muted = if s.light { 0x64636e } else { 0xaaa9b5 };
        let line = if s.light { 0x15141e16 } else { 0xffffff14 };
        let narrow = width < 740.;
        let mut nav = if narrow {
            row().id("prefs-tabs").overflow_x_scroll()
        } else {
            column()
                .id("prefs-nav")
                .w(px((width * 0.26).clamp(230., 280.)))
                .overflow_y_scroll()
                .child(
                    div()
                        .text_size(px(30.))
                        .font_weight(FontWeight::BOLD)
                        .mb_5()
                        .px_3()
                        .child("设置"),
                )
        }
        .flex_none()
        .gap_1();
        let editing = field.kind == Some(input::Kind::Settings);
        let mut search = row()
            .flex_none()
            .px_3()
            .h(px(42.))
            .rounded_full()
            .bg(rgba(0x9386ba22))
            .children(s.glass_layer(21.))
            .when(narrow, |d| d.w(px(224.)))
            .child(symbol(27, 18.));
        search = if editing {
            search.child(field.view(focus, cx)).child(
                div().cursor_pointer().child("×").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Cancel, cx)),
                ),
            )
        } else {
            search
                .cursor_pointer()
                .text_color(rgb(muted))
                .child(preferences::tr("搜索设置"))
                .child(div().flex_1())
                .child(div().text_xs().child(s.bindings.search_label()))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Edit(input::Kind::Settings), cx)),
                )
        };
        nav = nav.track_scroll(&self.nav_scroll).child(search);
        let mut index = if narrow { 1 } else { 2 };
        let filtering = editing && !field.value.trim().is_empty();
        let target = (self.tab, narrow, editing);
        let reveal = self.nav_target != Some(target);
        self.nav_target = Some(target);
        if editing && reveal {
            self.nav_scroll.scroll_to_item(index - 1)
        }
        let found = if filtering {
            results(&field.value).collect::<Vec<_>>()
        } else {
            vec![]
        };
        if filtering && found.is_empty() {
            nav = nav.child(
                div()
                    .p_3()
                    .text_color(rgb(muted))
                    .child(preferences::tr("没有找到相关设置")),
            )
        }
        for (tab, icon, name, _) in TABS {
            let hit = found.iter().find(|(t, _)| *t == tab);
            if filtering && hit.is_none() {
                continue;
            }
            if !filtering
                && !narrow
                && let Some(group) = match tab {
                    General => Some("基本"),
                    Tab::Appearance => Some("外观与歌词"),
                    Playback => Some("播放与声音"),
                    Accounts => Some("账号与同步"),
                    Tab::Downloads => Some("下载与网络"),
                    Tab::Performance => Some("其他"),
                    _ => None,
                }
            {
                nav = nav.child(
                    div()
                        .mt_3()
                        .mb_1()
                        .px_3()
                        .text_color(rgb(muted))
                        .text_size(px(12.))
                        .child(preferences::tr(group)),
                );
                index += 1;
            }
            if reveal && !editing && tab == self.tab {
                self.nav_scroll.scroll_to_item(index)
            }
            index += 1;
            nav = nav.child(
                row()
                    .flex_none()
                    .h(px(42.))
                    .px_3()
                    .rounded_xl()
                    .cursor_pointer()
                    .when(tab == self.tab, |d| {
                        d.bg(rgba(accent << 8 | 0x26))
                            .text_color(rgb(accent))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(|d| d.bg(rgba(0x9581ec24)))
                    .child(symbol(icon, 20.))
                    .child(div().truncate().child(preferences::tr(
                        hit.map_or_else(|| name.to_string(), |(_, label)| label.clone()),
                    )))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(Preferences(tab), cx)),
                    ),
            );
        }
        let (_, _, title, desc) = TABS[self.tab as usize];
        let t = self
            .changed
            .map_or(1., |i| (i.elapsed().as_secs_f32() / 0.26).min(1.));
        if t < 1. {
            win.request_animation_frame()
        }
        let f = chrome::ease(t, [0.2, 0., 0., 1.]);
        let mut body = column().gap_3().pt(px(12. * (1. - f))).opacity(f);
        let group =
            |label: &'static str,
             items: &[(usize, u8, &'static str, &'static str, bool, super::Action)]| {
                let mut cards = column()
                    .rounded(px(16.))
                    .border_1()
                    .border_color(rgba(line))
                    .overflow_hidden()
                    .when(!s.has_glass(), |d| d.bg(rgb(s.card())))
                    .children(s.glass_layer(16.));
                for (i, &(slot, icon, name, note, on, action)) in items.iter().enumerate() {
                    let track = Switch(format!("settings-{slot}").into(), on);
                    cards = cards.child(
                        row()
                            .gap(px(14.))
                            .px(px(18.))
                            .min_h(px(64.))
                            .cursor_pointer()
                            .hover(|d| d.bg(rgba(0x99999910)))
                            .child(symbol(icon, 22.).text_color(rgb(muted)))
                            .child(
                                row()
                                    .flex_1()
                                    .min_w_0()
                                    .py_3()
                                    .when(i > 0, |r| r.border_t_1().border_color(rgba(line)))
                                    .child(
                                        column()
                                            .flex_1()
                                            .min_w_0()
                                            .gap_1()
                                            .child(preferences::tr(name))
                                            .child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(rgb(muted))
                                                    .child(preferences::tr(note)),
                                            ),
                                    )
                                    .child(track),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |p, _, _, cx| p.act(action, cx)),
                            ),
                    );
                }
                column()
                    .gap_2()
                    .pb_2()
                    .child(
                        div()
                            .px_1()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(muted))
                            .child(preferences::tr(label)),
                    )
                    .child(cards)
            };
        let ui = s.player_ui;
        body = match self.tab {
            Tab::Performance => body
                .child(group(
                    "渲染",
                    &[(
                        21,
                        49,
                        "低性能模式",
                        "停用动态背景，播放页按约 30 帧刷新，保留歌词与播放进度",
                        s.system.economy,
                        System(diagnostics::Op::Economy),
                    )],
                ))
                .child(group(
                    "日志",
                    &[(
                        22,
                        29,
                        "写入日志文件",
                        "仅记录页面和连接状态，文件达到 1 MiB 后轮换",
                        s.system.logging,
                        System(diagnostics::Op::Logging),
                    )],
                )),
            General => body.child(
                row()
                    .child(symbol(63, 22.))
                    .child("界面主题")
                    .child(div().flex_1())
                    .child(button("外观设置", false, Preferences(Tab::Appearance), cx)),
            ),
            Tab::Appearance => body.child(s.appearance_view(win, cx)),
            #[cfg(any(windows, target_os = "linux"))]
            Tab::Keys => body.child(group(
                "系统",
                &[(
                    19,
                    54,
                    "启用全局快捷键",
                    "窗口在后台时也能控制播放，实际键位由系统确认",
                    s.shortcuts,
                    Shortcuts(!s.shortcuts),
                )],
            )),
            Tab::Home => {
                let content = group(
                    "内容",
                    &[
                        (
                            17,
                            27,
                            "探索页搜索历史",
                            "显示并记录探索页的搜索关键词",
                            s.remember_search,
                            Home(home::Op::History),
                        ),
                        (
                            18,
                            14,
                            "国际化模式",
                            "启用 YouTube Music 国际化模式以访问海外内容",
                            s.international,
                            Home(home::Op::International),
                        ),
                    ],
                );
                body.child(div().text_sm().text_color(rgb(muted)).child("首页与媒体库"))
                    .child(s.layout_editor(width, &mut self.layout, win, cx))
                    .child(content)
            }
            Tab::Player => body
                .child(
                    row()
                        .child("封面样式")
                        .child(button(
                            "卡片",
                            !ui.disc,
                            PlayerElement(Element::Disc(false)),
                            cx,
                        ))
                        .child(button(
                            "黑胶唱片",
                            ui.disc,
                            PlayerElement(Element::Disc(true)),
                            cx,
                        )),
                )
                .child(group(
                    "封面",
                    &[(
                        1,
                        1,
                        "音源徽标",
                        "在封面右下角显示播放来源",
                        ui.badge,
                        PlayerElement(Element::Badge),
                    )],
                ))
                .child(group(
                    "播放页元素",
                    &[
                        (
                            2,
                            14,
                            "正在播放标题",
                            "在专辑名称上方显示标题",
                            ui.title,
                            PlayerElement(Element::Title),
                        ),
                        (
                            3,
                            34,
                            "底部工具栏",
                            "显示收藏、队列、定时和音频工具",
                            ui.dock,
                            PlayerElement(Element::Dock),
                        ),
                    ],
                ))
                .child(group(
                    "音频信息",
                    &[
                        (
                            12,
                            1,
                            "格式",
                            "显示源音频编码格式",
                            ui.info[0],
                            PlayerElement(Element::Info(0)),
                        ),
                        (
                            13,
                            1,
                            "码率",
                            "显示每秒千比特数",
                            ui.info[1],
                            PlayerElement(Element::Info(1)),
                        ),
                        (
                            14,
                            1,
                            "声道",
                            "显示源音频声道数",
                            ui.info[2],
                            PlayerElement(Element::Info(2)),
                        ),
                        (
                            15,
                            1,
                            "采样率",
                            "显示源音频采样频率",
                            ui.info[3],
                            PlayerElement(Element::Info(3)),
                        ),
                        (
                            16,
                            1,
                            "位深",
                            "显示每个采样的位数",
                            ui.info[4],
                            PlayerElement(Element::Info(4)),
                        ),
                    ],
                ))
                .child(group(
                    "背景与动效",
                    &[(
                        4,
                        39,
                        "动态背景",
                        "让封面色彩随播放进度流动",
                        s.dynamic,
                        Dynamic,
                    )],
                )),
            Lyrics => body.child(group(
                "歌词显示",
                &[
                    (
                        5,
                        32,
                        "逐字高亮",
                        "使用歌词自带的逐字时间信息",
                        s.words,
                        Words,
                    ),
                    (6, 32, "翻译", "显示歌词译文", s.translation, Translation),
                    (7, 32, "注音", "在译文下方显示注音", s.roman, Roman),
                    (8, 39, "歌词模糊", "柔化当前行以外的歌词", s.blur, Blur),
                    (
                        9,
                        34,
                        "居中对齐",
                        "将歌词置于歌词区域中央",
                        s.lyric_center,
                        LyricCenter,
                    ),
                ],
            )),
            Accounts => body.child(group(
                "网易云音乐",
                &[
                    (
                        10,
                        36,
                        "记住登录",
                        "在当前设备加密保存登录信息",
                        s.remember,
                        Remember,
                    ),
                    (
                        11,
                        8,
                        "同步听歌记录",
                        "实际播放满 1 秒后结算，不计暂停时间",
                        s.sync_history,
                        HistorySync,
                    ),
                ],
            )),
            _ => body,
        };
        let pane = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .max_w(px(760.))
            .pt(px(18.))
            .child(
                div()
                    .text_size(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .child(preferences::tr(title)),
            )
            .child(
                div()
                    .mt_2()
                    .mb_6()
                    .text_color(rgb(muted))
                    .text_size(px(13.))
                    .child(preferences::tr(desc)),
            )
            .child(
                div()
                    .id(("settings-scroll", self.tab as usize))
                    .when_some(self.test_scroll.as_ref(), |d, scroll| {
                        d.track_scroll(scroll)
                    })
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .pb_8()
                    .child(
                        body.child(
                            div()
                                .id(("settings-tools", self.tab as usize))
                                .overflow_x_scroll()
                                .child(extra),
                        ),
                    ),
            );
        (if narrow {
            column()
        } else {
            div().flex().justify_center()
        })
        .flex_1()
        .min_h_0()
        .gap(px(if narrow {
            8.
        } else {
            (width * 0.05).clamp(28., 72.)
        }))
        .child(nav)
        .child(pane)
    }
}
