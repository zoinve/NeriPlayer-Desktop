use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Area {
    Body,
    Appearance,
    Extra,
}

#[derive(Clone, Copy)]
pub(super) enum Anchor {
    Card(&'static str),
    Child(Area, usize),
    OptionalExtra(usize, usize),
    // Negative indices count from the end, past any variable-length task list.
    Group(SearchGroup, isize),
}

pub(super) struct Hit {
    pub tab: Tab,
    pub label: String,
    pub anchor: Option<Anchor>,
}

// Child indices are local to the unwrapped Div returned by appearance_view,
// preferences_view (the start of `extra`), or the panel body. Measure the
// actual layout, including any expanded controls, rather than assuming heights.
use self::Anchor::{Card, Child, Group, OptionalExtra};
use self::Area::{Appearance, Body, Extra};
const ITEMS: &[(Tab, &str, &str, Anchor)] = &[
    (General, "界面主题", "外观设置", Child(Body, 0)),
    (General, "语言", "", Child(Extra, 0)),
    (General, "启动页面", "默认启动页面", Child(Extra, 1)),
    (General, "轻量模式", "后台刷新", Child(Extra, 2)),
    #[cfg(windows)]
    (General, "关闭到托盘", "", Child(Extra, 3)),
    #[cfg(windows)]
    (General, "开机自启", "自动启动", Child(Extra, 4)),
    #[cfg(windows)]
    (General, "启动到托盘", "隐藏窗口", OptionalExtra(5, 4)),
    (Tab::Home, "首页栏目", "调整顺序 推荐歌单", Child(Body, 1)),
    (
        Tab::Home,
        "探索页搜索历史",
        "搜索关键词",
        Card("探索页搜索历史"),
    ),
    (Tab::Home, "国际化模式", "YouTube Music", Card("国际化模式")),
    #[cfg(any(windows, target_os = "linux"))]
    (
        Tab::Keys,
        "启用全局快捷键",
        "系统热键",
        Card("启用全局快捷键"),
    ),
    (
        Tab::Appearance,
        "主题模式",
        "浅色 深色 跟随系统",
        Child(Appearance, 1),
    ),
    (Tab::Appearance, "强调色", "封面取色", Child(Appearance, 2)),
    (Tab::Appearance, "背景偏色", "强度", Child(Appearance, 3)),
    (Tab::Appearance, "文字大小", "", Child(Appearance, 4)),
    (Tab::Appearance, "界面缩放", "", Child(Appearance, 6)),
    (Tab::Appearance, "应用字体", "", Child(Appearance, 7)),
    (
        Tab::Appearance,
        "背景图片",
        "壁纸 模糊 不透明度 暗化",
        Child(Appearance, 9),
    ),
    (
        Tab::Appearance,
        "增强毛玻璃",
        "玻璃效果 模糊半径 glass blur",
        Child(Appearance, 11),
    ),
    (Tab::Appearance, "应用图标", "托盘", Child(Appearance, 12)),
    (Tab::Player, "封面样式", "黑胶唱片 卡片", Child(Body, 0)),
    (Tab::Player, "音源徽标", "播放来源", Card("音源徽标")),
    (Tab::Player, "正在播放标题", "", Card("正在播放标题")),
    (
        Tab::Player,
        "底部工具栏",
        "收藏 队列 定时",
        Card("底部工具栏"),
    ),
    (Tab::Player, "音质切换", "", Card("音质切换")),
    (Tab::Player, "格式", "音频信息 编码", Card("格式")),
    (Tab::Player, "码率", "音频信息", Card("码率")),
    (Tab::Player, "声道", "音频信息", Card("声道")),
    (Tab::Player, "采样率", "音频信息", Card("采样率")),
    (Tab::Player, "位深", "音频信息", Card("位深")),
    (Tab::Player, "动态背景", "", Card("动态背景")),
    (Tab::Player, "音频律动", "", Child(Extra, 0)),
    (Tab::Player, "封面模糊背景", "", Child(Extra, 1)),
    (Tab::Player, "封面模糊程度", "", Child(Extra, 2)),
    (Tab::Player, "背景暗化", "", Child(Extra, 2)),
    (Lyrics, "逐字高亮", "", Card("逐字高亮")),
    (Lyrics, "翻译", "译文", Card("翻译")),
    (Lyrics, "注音", "", Card("注音")),
    (Lyrics, "歌词模糊", "", Card("歌词模糊")),
    (Lyrics, "居中对齐", "", Card("居中对齐")),
    (Lyrics, "翻译字号", "", Child(Extra, 0)),
    (Lyrics, "歌词字体", "", Child(Extra, 1)),
    (Lyrics, "默认歌词来源", "默认歌词源", Child(Extra, 2)),
    (Lyrics, "优先逐字歌词", "", Child(Extra, 3)),
    (Lyrics, "高级歌词动画", "弹簧滚动", Child(Extra, 4)),
    (Lyrics, "长音动画触发时长", "", Child(Extra, 5)),
    (Lyrics, "歌词模糊强度", "模糊程度", Child(Extra, 6)),
    (
        Lyrics,
        "歌词字号",
        "",
        Group(SearchGroup::LyricAdjustments, 0),
    ),
    (
        Lyrics,
        "行距",
        "歌词行距",
        Group(SearchGroup::LyricAdjustments, 1),
    ),
    (
        Lyrics,
        "全局偏移",
        "歌词偏移",
        Group(SearchGroup::LyricAdjustments, 2),
    ),
    (
        Lyrics,
        "时间校准",
        "当前歌曲 跟随来源 归零",
        OptionalExtra(8, 7),
    ),
    (
        Lyrics,
        "选择歌词文件",
        "导入歌词",
        Group(SearchGroup::LyricTools, 0),
    ),
    (
        Lyrics,
        "多源匹配",
        "歌词匹配 恢复自动",
        Group(SearchGroup::LyricTools, 0),
    ),
    (
        Playback,
        "淡入淡出",
        "暂停 恢复 淡入时长 淡出时长",
        Child(Extra, 0),
    ),
    (
        Playback,
        "切歌交叉淡化",
        "切歌淡入时长 切歌淡出时长",
        Child(Extra, 1),
    ),
    (Playback, "双击播放", "", Child(Extra, 2)),
    (Playback, "上一首重新播放", "", Child(Extra, 3)),
    (Playback, "记住播放进度", "记住进度", Child(Extra, 4)),
    (Playback, "记住长音频进度", "", Child(Extra, 5)),
    (Playback, "记住播放模式", "循环 随机", Child(Extra, 6)),
    (
        Playback,
        "B 站自动跳过赞助片段",
        "B站 SponsorBlock",
        Child(Extra, 7),
    ),
    (Playback, "歌曲情绪", "情绪分析来源 节拍", Child(Extra, 8)),
    (
        Playback,
        "播放速度",
        "倍速",
        Group(SearchGroup::Playback, 0),
    ),
    (
        Playback,
        "定时暂停",
        "定时关闭 睡眠定时",
        Group(SearchGroup::Playback, 1),
    ),
    (
        Playback,
        "均衡器",
        "EQ 频段",
        Group(SearchGroup::Playback, 3),
    ),
    (Accounts, "记住登录", "网易云音乐", Child(Extra, 1)),
    (Accounts, "同步听歌记录", "网易云音乐", Child(Extra, 3)),
    (Accounts, "YouTube Music 内容语言", "", Child(Extra, 4)),
    (Accounts, "YouTube Music 内容地区", "", Child(Extra, 5)),
    (Accounts, "隐藏露骨内容", "YouTube Music", Child(Extra, 6)),
    (Accounts, "隐藏音乐视频", "YouTube Music", Child(Extra, 7)),
    (
        Local,
        "本地音乐来源",
        "添加文件 文件夹 重新扫描",
        Child(Extra, 0),
    ),
    (Tab::Together, "服务器地址", "", Child(Extra, 0)),
    (Tab::Together, "昵称", "身份", Child(Extra, 1)),
    (
        Tab::Together,
        "允许听众控制",
        "允许成员控制",
        Child(Extra, 2),
    ),
    (
        Tab::Together,
        "成员变动自动暂停",
        "成员变化时自动暂停",
        Child(Extra, 2),
    ),
    (
        Tab::Together,
        "下发音频直链",
        "分享音频链接",
        Child(Extra, 2),
    ),
    (Tab::Together, "重置身份", "", Child(Extra, 2)),
    (
        Tab::Downloads,
        "写入元数据",
        "内嵌歌词 标准化歌词嵌入",
        Child(Extra, 0),
    ),
    (Tab::Downloads, "跟随播放音质", "下载音质", Child(Extra, 1)),
    (Tab::Downloads, "下载文件名格式", "", Child(Extra, 2)),
    (
        Tab::Downloads,
        "下载管理",
        "查看下载 全部取消",
        Group(SearchGroup::Downloads, 0),
    ),
    (
        Tab::Downloads,
        "同时下载",
        "并行 并发数 下载并发",
        Group(SearchGroup::Downloads, -2),
    ),
    (
        Tab::Downloads,
        "下载目录",
        "保存目录 选择目录",
        Group(SearchGroup::Downloads, -1),
    ),
    (Tab::Storage, "缓存大小上限", "空间", Child(Extra, 0)),
    (Tab::Storage, "缓存位置", "封面缓存 目录", Child(Extra, 1)),
    (
        Tab::Storage,
        "存储占用详情",
        "清除缓存 清理缓存 图片缓存 首页封面缓存 已下载文件 磁盘占用",
        Child(Extra, 2),
    ),
    (Tab::Performance, "低性能模式", "渲染", Card("低性能模式")),
    (
        Tab::Performance,
        "写入日志文件",
        "写入文件",
        Card("写入日志文件"),
    ),
    (Tab::Performance, "日志级别", "", Child(Extra, 0)),
    (Tab::Performance, "诊断目录", "崩溃", Child(Extra, 1)),
];

fn localized(text: &'static str) -> String {
    format!("{text} {}", preferences::tr(text)).to_lowercase()
}

fn keywords(text: &'static str) -> String {
    text.split_whitespace()
        .map(localized)
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn rank(query: &str) -> Vec<Hit> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return vec![];
    }
    let mut hits = Vec::new();
    for (tab, _, name, desc) in TABS {
        let section = localized(name);
        let label = preferences::tr(name);
        let start = hits.len();
        let score = |title: &str, keys: &str, note: &str| {
            query
                .split_whitespace()
                .map(|word| {
                    if title.split_whitespace().any(|s| s == word) {
                        Some(0usize)
                    } else if title.contains(word) {
                        Some(1)
                    } else if keys.contains(word) {
                        Some(4)
                    } else if section.contains(word) {
                        Some(10)
                    } else if note.contains(word) {
                        Some(14)
                    } else {
                        None
                    }
                })
                .sum::<Option<usize>>()
        };
        if let Some(cost) = score(&section, "", &localized(desc)) {
            hits.push((
                cost,
                Hit {
                    tab,
                    label: label.to_string(),
                    anchor: None,
                },
            ));
        }
        for &(_, title, aliases, anchor) in ITEMS.iter().filter(|entry| entry.0 == tab) {
            if let Some(cost) = score(&localized(title), &keywords(aliases), "") {
                hits.push((
                    cost,
                    Hit {
                        tab,
                        label: format!("{label} · {}", preferences::tr(title)),
                        anchor: Some(anchor),
                    },
                ));
            }
        }
        // Keep section-level discovery for tools rendered inside opaque subviews.
        if hits.len() == start
            && let Some(cost) = score(&section, &keywords(TERMS[tab as usize]), &localized(desc))
        {
            hits.push((
                cost + 10,
                Hit {
                    tab,
                    label: label.to_string(),
                    anchor: None,
                },
            ));
        }
    }
    hits.sort_by_key(|(cost, _)| *cost);
    hits.into_iter().take(50).map(|(_, hit)| hit).collect()
}

type Measurement = Rc<Cell<Option<Bounds<Pixels>>>>;

pub(super) struct Flash {
    visible: Rc<Cell<bool>>,
    inner: Measurement,
    anchor: Anchor,
    start: Option<(Instant, f32)>,
    scrolling: bool,
}

pub(super) struct Target {
    visible: Rc<Cell<bool>>,
    anchor: Anchor,
    bounds: Measurement,
    inner: Measurement,
    scroll: ScrollHandle,
    motion: Option<(f32, f32)>,
    alpha: f32,
}

impl Flash {
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn new(anchor: Anchor) -> Self {
        Self {
            visible: Rc::default(),
            inner: Rc::default(),
            anchor,
            start: None,
            scrolling: true,
        }
    }

    pub(super) fn observe_group(&self, group: SearchGroup, view: Div) -> Div {
        let Group(expected, index) = self.anchor else {
            return view;
        };
        if expected != group {
            return view;
        }
        let inner = self.inner.clone();
        view.on_children_prepainted(move |children, _, _| {
            let start = if index < 0 { children.len() } else { 0 };
            inner.set(
                start
                    .checked_add_signed(index)
                    .and_then(|i| children.get(i).copied()),
            );
        })
    }

    pub fn frame(
        &mut self,
        tab: Tab,
        state: &State,
        scroll: &ScrollHandle,
        win: &mut Window,
    ) -> Option<Target> {
        let (at, from) = *self
            .start
            .get_or_insert_with(|| (Instant::now(), f32::from(scroll.offset().y)));
        let t = at.elapsed().as_secs_f32();
        if t >= 1.8 {
            return None;
        }
        win.request_animation_frame();
        let motion = self
            .scrolling
            .then(|| (from, chrome::ease((t / 0.38).min(1.), SOFT)));
        self.scrolling &= t < 0.38;
        let alpha = if t < 0.24 {
            chrome::ease(t / 0.24, STANDARD)
        } else {
            1. - chrome::ease(((t - 0.88) / 0.72).clamp(0., 1.), STANDARD)
        };
        // shell.rs builds the nested views before frame(), but their prepaint
        // callbacks run afterwards. Drop any measurement from the previous frame.
        self.inner.set(None);
        let anchor = match self.anchor {
            Child(Extra, 0) if tab == Tab::Player && !state.dynamic => Card("动态背景"),
            Child(Extra, 2) if tab == Tab::Player && !state.prefs.cover_blur => Child(Extra, 1),
            Child(Extra, 6) if tab == Lyrics && !state.blur => Card("歌词模糊"),
            Group(SearchGroup::Downloads, _) => Child(Extra, 3),
            Group(SearchGroup::Playback, _) => Child(Extra, 9),
            Group(SearchGroup::LyricAdjustments, _) => Child(Extra, 7),
            Group(SearchGroup::LyricTools, _) => OptionalExtra(9, 2),
            anchor => anchor,
        };
        Some(Target {
            visible: self.visible.clone(),
            anchor,
            bounds: Rc::default(),
            inner: self.inner.clone(),
            scroll: scroll.clone(),
            motion,
            alpha,
        })
    }
}

pub(super) fn matches_card(target: &Option<Target>, title: &str) -> bool {
    matches!(target.as_ref().map(|t| t.anchor), Some(Card(name)) if name == title)
}

pub(super) fn observe(view: Div, target: &Option<Target>, area: Area) -> Div {
    let Some(active) = target else { return view };
    match active.anchor {
        Child(parent, index) if parent == area => measure(view, target, index),
        OptionalExtra(index, fallback) if area == Extra => {
            let measured = active.bounds.clone();
            view.on_children_prepainted(move |children, _, _| {
                measured.set(
                    children
                        .get(index)
                        .or_else(|| children.get(fallback))
                        .copied(),
                )
            })
        }
        _ => view,
    }
}

pub(super) fn measure(view: Div, target: &Option<Target>, index: usize) -> Div {
    let Some(target) = target else { return view };
    let measured = target.bounds.clone();
    view.on_children_prepainted(move |children, _, _| measured.set(children.get(index).copied()))
}

impl Target {
    pub fn overlay(self, accent: u32) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |_, _, win, _| {
                let Some(bounds) = self
                    .inner
                    .get()
                    .filter(|b| b.size.height > px(0.))
                    .or_else(|| self.bounds.get().filter(|b| b.size.height > px(0.)))
                else {
                    return;
                };
                if let Some((from, progress)) = self.motion {
                    let scroll = &self.scroll;
                    let mut offset = scroll.offset();
                    // Descendant layout bounds already include the current scroll offset.
                    let dy = scroll.bounds().center().y - bounds.center().y;
                    let end = f32::from(offset.y + dy)
                        .clamp(-f32::from(scroll.max_offset().y).max(0.), 0.);
                    offset.y = px(from + (end - from) * progress);
                    scroll.set_offset(offset);
                }
                self.visible.set(
                    self.motion.is_none()
                        && self.alpha > 0.8
                        && self.scroll.bounds().contains(&bounds.center()),
                );
                let color = |opacity: f32| rgba(accent << 8 | (opacity * self.alpha) as u32);
                win.paint_quad(gpui::quad(
                    bounds,
                    px(12.),
                    color(22.),
                    px(2.),
                    color(255.),
                    BorderStyle::Solid,
                ));
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}
