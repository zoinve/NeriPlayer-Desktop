use super::Action::Preference as Set;
use super::*;
use neri_model::TrackSource;
use neri_platform::api::youtube::{
    self,
    content::{CONTENT_COUNTRY_CODES, CONTENT_LANGUAGE_TAGS, ContentPreferences},
};
use settings::Tab;

const PAGES: [Page; 9] = [
    Page::Home,
    Page::Netease,
    Page::Explore,
    Page::Library,
    Page::Lists,
    Page::Favorites,
    Page::Recent,
    Page::Queue,
    Page::Settings,
];
const LANGS: [&str; 5] = ["跟随系统", "简体中文", "繁體中文", "English", "日本語"];
const LIMITS: [u64; 5] = [32, 64, 128, 256, 512];
const YT_SOURCES: [&str; 6] = [
    "automatic",
    "visionos",
    "android_vr",
    "web_remix",
    "tv_html5",
    "web_creator",
];
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Options {
    language: usize,
    page: usize,
    pub tray: bool,
    pub start_hidden: bool,
    autostart: bool,
    double: bool,
    pub restart: bool,
    pub fade: bool,
    pub crossfade: bool,
    pub durations: [u32; 4],
    pub forget_position: bool,
    pub forget_mode: bool,
    pub long_form: bool,
    pub lightweight: bool,
    pub static_audio: bool,
    pub cover_blur: bool,
    pub cover_radius: u8,
    pub cover_dim: u8,
    pub hide_quality: bool,
    pub exclusive: bool,
    pub local_fallback: bool,
    pub skip_sponsors: bool,
    pub mood: bool,
    pub local_mood: bool,
    drc: bool,
    yt_source: usize,
    pub room_id: String,
    pub member_control: bool,
    pub pause_changes: bool,
    pub share_links: bool,
    content: [usize; 2],
    explicit: bool,
    videos: bool,
    pub translation: i16,
    pub advanced: bool,
    pub threshold: u64,
    pub lyric_face: usize,
    pub blur: i16,
    pub limit: usize,
    cache_dir: Option<PathBuf>,
    pub follow: bool,
    pub downloads: sound::Preferences,
    pub tags: bool,
    pub standard_lrc: bool,
    pub template: String,
    pub lyric_source: usize,
    pub prefer_lines: bool,
    pub log_level: usize,
    pub dsp: neri_playback::dsp_settings::AudioEffectsSettings,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            language: 1,
            page: 0,
            tray: false,
            start_hidden: false,
            autostart: false,
            double: false,
            restart: false,
            fade: false,
            crossfade: false,
            durations: [300, 300, 1500, 1500],
            forget_position: false,
            forget_mode: false,
            long_form: false,
            lightweight: false,
            static_audio: false,
            cover_blur: false,
            cover_radius: 15,
            cover_dim: 20,
            hide_quality: false,
            exclusive: false,
            local_fallback: false,
            skip_sponsors: false,
            mood: false,
            local_mood: false,
            drc: false,
            yt_source: 0,
            room_id: uuid::Uuid::new_v4().to_string(),
            member_control: true,
            pause_changes: true,
            share_links: false,
            content: [0; 2],
            explicit: false,
            videos: false,
            translation: 100,
            advanced: true,
            threshold: 700,
            lyric_face: 0,
            blur: 100,
            limit: 2,
            cache_dir: None,
            follow: false,
            downloads: Default::default(),
            tags: false,
            standard_lrc: false,
            template: "%artist% - %title%".into(),
            lyric_source: 0,
            prefer_lines: false,
            log_level: 1,
            dsp: Default::default(),
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum Edit {
    Language,
    StartPage,
    Tray,
    Startup,
    Hidden,
    Double,
    Restart,
    Fade,
    Crossfade,
    DurationMs(usize, i32),
    Progress,
    Mode,
    Long,
    Light,
    Reactive,
    CoverBlur,
    CoverRadius(i16),
    CoverDim(i16),
    Quality,
    Exclusive,
    LocalFallback,
    SkipSponsors,
    Mood,
    MoodSource(bool),
    Drc,
    YtSource,
    MemberControl,
    PauseChanges,
    ShareLinks,
    ResetIdentity,
    Content(usize, isize),
    Explicit,
    Videos,
    Translation(i16),
    Blur(i16),
    Limit,
    Cache(bool),
    Follow,
    Download(usize),
    Tags,
    Standard,
    Source,
    PreferWords,
    Advanced,
    Threshold(i64),
    Face,
    Level,
}
use Edit::*;
impl Options {
    pub(super) fn yt_source(&self) -> &'static str {
        YT_SOURCES[self.yt_source]
    }
    fn content_code(&self, i: usize) -> &'static str {
        [CONTENT_LANGUAGE_TAGS, CONTENT_COUNTRY_CODES][i]
            .get(self.content[i].wrapping_sub(1))
            .copied()
            .unwrap_or("")
    }
    pub(super) fn apply_content(&self, international: bool) {
        youtube::set_locale_preferences(
            international,
            ["", "zh-CN", "zh-TW", "en", "ja"][self.language],
        );
        youtube::set_content_preferences(ContentPreferences {
            language: self.content_code(0).into(),
            country: self.content_code(1).into(),
            hide_explicit: self.explicit,
            hide_music_videos: self.videos,
        });
    }
    fn location(&self) -> Option<PathBuf> {
        self.cache_dir
            .clone()
            .or_else(|| state_file()?.parent().map(PathBuf::from))
            .map(|p| p.join("NeriPlayer-Covers"))
    }
    pub(super) fn configure_cache(&self) {
        crate::artwork::disk::configure(self.location(), self.bytes())
    }
    pub fn initialize(&mut self) {
        self.yt_source %= YT_SOURCES.len();
        neri_playback::decoder::set_keep_dynamic_range_compression(self.drc);
        if uuid::Uuid::parse_str(&self.room_id).is_err() {
            self.room_id = uuid::Uuid::new_v4().to_string()
        }
        for (i, list) in [CONTENT_LANGUAGE_TAGS, CONTENT_COUNTRY_CODES]
            .iter()
            .enumerate()
        {
            self.content[i] %= list.len() + 1
        }
        self.dsp = std::mem::take(&mut self.dsp).normalized();
        for ms in &mut self.durations {
            *ms = (*ms).clamp(100, 10000);
        }
        self.language %= LANGS.len();
        self.page %= PAGES.len();
        self.limit %= LIMITS.len();
        self.lyric_source %= 7;
        self.log_level %= 4;
        self.translation = self.translation.clamp(60, 120);
        self.lyric_face %= 3;
        self.threshold = self.threshold.clamp(300, 2000);
        self.blur = self.blur.clamp(10, 150);
        self.cover_radius = self.cover_radius.min(100);
        self.cover_dim = self.cover_dim.min(100);
        neri_playback::player::set_exclusive_output(self.exclusive);
        locale(self.language);
    }
    pub fn start_page(&self) -> super::Page {
        PAGES[self.page]
    }
    pub fn play_click(&self, n: usize) -> bool {
        !self.double || n == 2
    }
    pub fn bytes(&self) -> u64 {
        LIMITS[self.limit] << 20
    }
}
thread_local! {
    static DICT:std::cell::RefCell<std::collections::HashMap<String,String>>=Default::default();
}
fn locale(mut lang: usize) {
    if lang == 0 {
        let code = std::env::var("LANG").unwrap_or_default();
        #[cfg(windows)]
        let code = {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GetUserDefaultLocaleName(buf: *mut u16, n: i32) -> i32;
            }
            let mut buf = [0u16; 85];
            let n = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), 85) };
            if n > 1 {
                String::from_utf16_lossy(&buf[..n as usize - 1])
            } else {
                code
            }
        };
        lang = if code.starts_with("en") {
            3
        } else if code.starts_with("ja") {
            4
        } else if code.contains("TW") || code.contains("HK") {
            2
        } else {
            1
        };
    }
    fn collect(
        a: &serde_json::Value,
        b: &serde_json::Value,
        out: &mut std::collections::HashMap<String, String>,
    ) {
        if let Some(obj) = a.as_object() {
            for (k, v) in obj {
                collect(v, &b[k], out)
            }
        } else if let (Some(zh), Some(tr)) = (a.as_str(), b.as_str())
            && !zh.is_empty()
            && !tr.contains('{')
        {
            out.insert(zh.into(), tr.into());
        }
    }
    DICT.with_borrow_mut(|m| {
        m.clear();
        let raw = match lang {
            2 => include_str!("../../../../src/i18n/zh-TW.json"),
            3 => include_str!("../../../../src/i18n/en.json"),
            4 => include_str!("../../../../src/i18n/ja.json"),
            _ => return,
        };
        collect(
            &serde_json::from_str(include_str!("../../../../src/i18n/zh-CN.json")).unwrap(),
            &serde_json::from_str(raw).unwrap(),
            m,
        );
        for (zh, en, ja, tw) in [
            (
                "暂不可用",
                "Temporarily unavailable",
                "一時的に利用不可",
                "暫不可用",
            ),
            ("开启", "On", "オン", "開啟"),
            ("关闭", "Off", "オフ", "關閉"),
            ("常规", "General", "一般", "一般"),
            (
                "首页与内容",
                "Home and content",
                "ホームとコンテンツ",
                "首頁與內容",
            ),
            (
                "播放与音效",
                "Playback and effects",
                "再生と音響",
                "播放與音效",
            ),
            ("语言", "Language", "言語", "語言"),
            ("启动页面", "Start page", "起動ページ", "啟動頁面"),
            ("关闭到托盘", "Close to tray", "トレイに格納", "關閉至托盤"),
            ("轻量模式", "Lightweight mode", "軽量モード", "輕量模式"),
            ("开机自启", "Start at login", "ログイン時に起動", "開機自啟"),
            ("启动到托盘", "Start in tray", "トレイで起動", "啟動至托盤"),
            (
                "备份与恢复",
                "Backup and restore",
                "バックアップと復元",
                "備份與還原",
            ),
            (
                "本地音频兜底",
                "Local audio fallback",
                "ローカル音源で代替",
                "本機音訊備援",
            ),
            (
                "应用设置与偏好",
                "App preferences",
                "アプリの設定",
                "應用程式偏好設定",
            ),
            (
                "应用内与系统全局快捷键",
                "App and global shortcuts",
                "アプリとシステムのショートカット",
                "應用程式與全域快速鍵",
            ),
            (
                "各平台的默认播放音质",
                "Default quality by service",
                "サービス別の既定音質",
                "各平台的預設播放音質",
            ),
            (
                "选择输出设备与播放方式",
                "Output device and playback mode",
                "出力デバイスと再生方式",
                "選擇輸出裝置與播放方式",
            ),
            (
                "登录凭据与听歌记录",
                "Sign-in and listening history",
                "ログイン情報と再生履歴",
                "登入資訊與聆聽紀錄",
            ),
            (
                "服务器与房间身份",
                "Server and room identity",
                "サーバーとルーム内の名前",
                "伺服器與房間身分",
            ),
            (
                "渲染与诊断日志",
                "Rendering and diagnostics",
                "描画と診断ログ",
                "算繪與診斷日誌",
            ),
            (
                "版本信息与项目链接",
                "Version and project links",
                "バージョンとプロジェクトリンク",
                "版本資訊與專案連結",
            ),
        ] {
            m.insert(zh.into(), [tw, en, ja][lang - 2].into());
        }
    });
}
pub(super) fn tr(text: impl Into<SharedString>) -> SharedString {
    let s = text.into();
    DICT.with_borrow(|m| m.get(s.as_ref() as &str).cloned())
        .map(Into::into)
        .unwrap_or(s)
}
#[cfg(windows)]
fn startup(on: bool) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new(
        std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| "C:\\Windows".into())
            .join("System32/reg.exe"),
    );
    cmd.creation_flags(0x08000000).args([
        if on { "add" } else { "delete" },
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
        "/v",
        "NeriPlayerNative",
        "/f",
    ]);
    if on {
        cmd.args([
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{}\" --autostart", std::env::current_exe()?.display()),
        ]);
    }
    if cmd.output()?.status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("registry"))
    }
}
impl Player {
    pub(super) fn edit_preference(&mut self, edit: Edit, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let o = &mut s.state.prefs;
        match edit {
            Language => {
                o.language = (o.language + 1) % LANGS.len();
                locale(o.language)
            }
            StartPage => o.page = (o.page + 1) % PAGES.len(),
            Tray => o.tray = !o.tray,
            Startup => {
                #[cfg(windows)]
                if !s.smoke
                    && std::env::var_os("NERI_WIN_TEST_DIR").is_none()
                    && startup(!o.autostart).is_err()
                {
                    s.status = "无法更改开机启动项".into();
                    return;
                }
                o.autostart = !o.autostart;
            }
            Hidden => o.start_hidden = !o.start_hidden,
            Double => o.double = !o.double,
            Restart => o.restart = !o.restart,
            Fade => o.fade = !o.fade,
            Crossfade => o.crossfade = !o.crossfade,
            DurationMs(i, d) => {
                o.durations[i] = o.durations[i].saturating_add_signed(d).clamp(100, 10000)
            }
            Progress => o.forget_position = !o.forget_position,
            Mode => o.forget_mode = !o.forget_mode,
            Long => o.long_form = !o.long_form,
            Light => o.lightweight = !o.lightweight,
            Reactive => o.static_audio = !o.static_audio,
            CoverBlur => o.cover_blur = !o.cover_blur,
            CoverRadius(d) => o.cover_radius = (o.cover_radius as i16 + d).clamp(0, 100) as u8,
            CoverDim(d) => o.cover_dim = (o.cover_dim as i16 + d).clamp(0, 100) as u8,
            Quality => o.hide_quality = !o.hide_quality,
            LocalFallback => o.local_fallback = !o.local_fallback,
            SkipSponsors => o.skip_sponsors = !o.skip_sponsors,
            Mood => o.mood = !o.mood,
            MoodSource(local) => o.local_mood = local,
            Drc => {
                o.drc = !o.drc;
                neri_playback::decoder::set_keep_dynamic_range_compression(o.drc)
            }
            YtSource => o.yt_source = (o.yt_source + 1) % YT_SOURCES.len(),
            MemberControl => o.member_control = !o.member_control,
            PauseChanges => o.pause_changes = !o.pause_changes,
            ShareLinks => o.share_links = !o.share_links,
            ResetIdentity => {
                o.room_id = uuid::Uuid::new_v4().to_string();
                s.status = "已重置身份，下次连接时生效".into()
            }
            Content(i, d) => {
                let n = [CONTENT_LANGUAGE_TAGS, CONTENT_COUNTRY_CODES][i].len() + 1;
                o.content[i] = (o.content[i] as isize + d).rem_euclid(n as isize) as usize
            }
            Explicit => o.explicit = !o.explicit,
            Videos => o.videos = !o.videos,
            Exclusive => {
                o.exclusive = !o.exclusive;
                neri_playback::player::set_exclusive_output(o.exclusive);
            }
            Translation(d) => o.translation = (o.translation + d).clamp(60, 120),
            Blur(d) => o.blur = (o.blur + d).clamp(10, 150),
            Limit => {
                o.limit = (o.limit + 1) % LIMITS.len();
                s.home.browse.trim(o.bytes());
                if !s.smoke {
                    o.configure_cache()
                }
            }
            Cache(true) => {
                let dialog = cx.prompt_for_paths(PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some("选择封面缓存目录".into()),
                });
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(paths))) = dialog.await else {
                        return;
                    };
                    let Some(dir) = paths.into_iter().next() else {
                        return;
                    };
                    let _ = this.update(cx, |p, cx| {
                        let s = p.shell.as_mut().unwrap();
                        s.state.prefs.cache_dir = Some(dir);
                        if !s.smoke {
                            s.state.prefs.configure_cache()
                        }
                        s.save();
                        cx.notify();
                    });
                })
                .detach();
                return;
            }
            Cache(false) => {
                o.cache_dir = None;
                if !s.smoke {
                    o.configure_cache()
                }
            }
            Follow => o.follow = !o.follow,
            Tags => o.tags = !o.tags,
            Standard => o.standard_lrc = !o.standard_lrc,
            Source => o.lyric_source = (o.lyric_source + 1) % 7,
            PreferWords => o.prefer_lines = !o.prefer_lines,
            Advanced => o.advanced = !o.advanced,
            Threshold(d) => o.threshold = o.threshold.saturating_add_signed(d).clamp(300, 2000),
            Face => o.lyric_face = (o.lyric_face + 1) % 3,
            Download(i) => {
                let source = &sound::sources()[i];
                let level = (o.downloads.level(source) + 1) % o.downloads.levels(source).len();
                o.downloads.commit_level(source, level);
            }
            Level => {
                o.log_level = (o.log_level + 1) % 4;
                s.diagnostics.level = o.log_level
            }
        }
        if matches!(edit, Language | Content(..) | Explicit | Videos) {
            o.apply_content(s.state.international)
        }
        s.save();
        if matches!(edit, Progress | Mode) {
            self.checkpoint(true)
        }
        cx.notify();
    }
}
impl Shell {
    pub(super) fn preferences_view(&self, cx: &Context<Player>) -> Vec<Div> {
        let o = &self.state.prefs;
        let card = |title: &str, note: &str, value: SharedString, on: bool, op| {
            self.system_card(11, title, note.into(), button(value, on, Set(op), cx))
        };
        let flag = |title: &'static str, note: &str, on: bool, op| {
            self.system_card(
                11,
                title,
                note.into(),
                settings::toggle(title, on, Set(op), cx),
            )
        };
        let percent = |title, value, op: fn(i16) -> Edit| {
            self.system_card(
                32,
                title,
                format!("{value}%"),
                row()
                    .child(button("−", false, Set(op(-10)), cx))
                    .child(button("+", false, Set(op(10)), cx)),
            )
        };
        match self.settings.tab {
            Tab::Together => vec![
                flag(
                    "允许成员控制",
                    "创建房间时允许成员请求播放控制",
                    o.member_control,
                    MemberControl,
                ),
                flag(
                    "成员变化时自动暂停",
                    "新建房间生效",
                    o.pause_changes,
                    PauseChanges,
                ),
                flag(
                    "分享音频链接",
                    "允许房间成员分享音频链接，本机仅发布平台曲目标识",
                    o.share_links,
                    ShareLinks,
                ),
                card(
                    "重置身份",
                    "下次连接使用新的随机身份",
                    "重置".into(),
                    false,
                    ResetIdentity,
                ),
            ],
            Tab::Accounts => {
                let selector = |i, title| {
                    let v = o.content_code(i);
                    self.system_card(
                        36,
                        title,
                        if v.is_empty() { "自动" } else { v }.into(),
                        row()
                            .child(button("‹", false, Set(Content(i, -1)), cx))
                            .child(button("›", false, Set(Content(i, 1)), cx)),
                    )
                };
                vec![
                    selector(0, "YouTube Music 内容语言"),
                    selector(1, "YouTube Music 内容地区"),
                    flag(
                        "隐藏露骨内容",
                        "YouTube Music · 刷新后生效",
                        o.explicit,
                        Explicit,
                    ),
                    flag(
                        "隐藏音乐视频",
                        "YouTube Music · 刷新后生效",
                        o.videos,
                        Videos,
                    ),
                ]
            }
            Tab::Quality => vec![
                card(
                    "YouTube 播放源",
                    "首选客户端不可用时自动切换",
                    if o.yt_source == 0 {
                        "自动"
                    } else {
                        o.yt_source()
                    }
                    .into(),
                    false,
                    YtSource,
                ),
                flag(
                    "本地音频兜底",
                    "网易云不可用或仅提供试听时，匹配已下载或导入的本地歌曲",
                    o.local_fallback,
                    LocalFallback,
                ),
            ],
            Tab::General => {
                let mut v = vec![
                    card("语言", "", LANGS[o.language].into(), false, Language),
                    card(
                        "启动页面",
                        "",
                        o.start_page().name().into(),
                        false,
                        StartPage,
                    ),
                    flag(
                        "轻量模式",
                        "减少后台刷新，停用动态背景，播放页按约 30 帧刷新",
                        o.lightweight,
                        Light,
                    ),
                ];
                #[cfg(windows)]
                {
                    v.push(flag("关闭到托盘", "关闭主窗口后继续播放", o.tray, Tray));
                    v.push(flag(
                        "开机自启",
                        "登录 Windows 时启动",
                        o.autostart,
                        Startup,
                    ));
                    if o.autostart {
                        v.push(flag(
                            "启动到托盘",
                            "仅在开机自启时隐藏窗口",
                            o.start_hidden,
                            Hidden,
                        ))
                    }
                }
                v
            }
            Tab::Playback => {
                let mut v = vec![];
                for (i, title, note, on, op) in [
                    (0, "淡入淡出", "暂停和恢复播放", o.fade, Fade),
                    (
                        2,
                        "切歌交叉淡化",
                        "新曲开始时淡出上一首",
                        o.crossfade,
                        Crossfade,
                    ),
                ] {
                    v.push(flag(title, note, on, op));
                    if on {
                        for j in i..i + 2 {
                            let step = if i == 0 { 100 } else { 500 };
                            v.push(
                                self.system_card(
                                    32,
                                    ["淡入时长", "淡出时长", "切歌淡入时长", "切歌淡出时长"][j],
                                    format!("{} ms", o.durations[j]),
                                    row()
                                        .child(button("−", false, Set(DurationMs(j, -step)), cx))
                                        .child(button("+", false, Set(DurationMs(j, step)), cx)),
                                ),
                            );
                        }
                    }
                }
                v.extend([
                    flag("双击播放", "音乐库、队列与网易云列表", o.double, Double),
                    flag(
                        "上一首重新播放",
                        "已播放超过 3 秒时返回开头",
                        o.restart,
                        Restart,
                    ),
                    flag(
                        "记住播放进度",
                        "恢复队列时继续播放",
                        !o.forget_position,
                        Progress,
                    ),
                    flag(
                        "记住长音频进度",
                        "为 10 分钟以上的曲目分别保存进度",
                        o.long_form,
                        Long,
                    ),
                    flag("记住播放模式", "恢复循环和随机顺序", !o.forget_mode, Mode),
                    flag(
                        "B 站自动跳过赞助片段",
                        "按社区标记跳过片段，一起听时暂停使用",
                        o.skip_sponsors,
                        SkipSponsors,
                    ),
                    flag("歌曲情绪", "在歌曲详情中显示情绪和节拍", o.mood, Mood),
                ]);
                if o.mood {
                    v.push(
                        self.system_card(
                            11,
                            "情绪分析来源",
                            "本地分析仅使用本机音频文件".into(),
                            row()
                                .child(button(
                                    "网易云标签",
                                    !o.local_mood,
                                    Set(MoodSource(false)),
                                    cx,
                                ))
                                .child(button("本地分析", o.local_mood, Set(MoodSource(true)), cx)),
                        ),
                    );
                }
                v
            }
            Tab::Player => vec![
                flag(
                    "封面模糊背景",
                    "有封面时替代动态背景",
                    o.cover_blur,
                    CoverBlur,
                ),
                percent("封面模糊程度", o.cover_radius as i16, CoverRadius),
                percent("背景暗化", o.cover_dim as i16, CoverDim),
                flag("音频律动", "背景随音乐变化", !o.static_audio, Reactive),
                flag("音质切换", "在播放页显示音质选择", !o.hide_quality, Quality),
            ],
            Tab::Lyrics => vec![
                card(
                    "歌词字体",
                    "播放页独立字体",
                    ["MiSans Bold", "MiSans Regular", "MiSans Semibold"][o.lyric_face].into(),
                    false,
                    Face,
                ),
                flag("高级歌词动画", "弹簧滚动与长音强调", o.advanced, Advanced),
                self.system_card(
                    32,
                    "长音动画触发时长",
                    format!("{} ms", o.threshold),
                    row()
                        .child(button("−", false, Set(Threshold(-100)), cx))
                        .child(button("+", false, Set(Threshold(100)), cx)),
                ),
                card(
                    "默认歌词来源",
                    "优先匹配，找不到时自动回退",
                    [
                        "自动",
                        "网易云音乐",
                        "QQ 音乐",
                        "酷狗",
                        "LRCLIB",
                        "AMLL TTML",
                        "YouTube Music",
                    ][o.lyric_source]
                        .into(),
                    false,
                    Source,
                ),
                flag(
                    "优先逐字歌词",
                    "影响下次歌词匹配",
                    !o.prefer_lines,
                    PreferWords,
                ),
                percent("翻译字号", o.translation, Translation),
                percent("歌词模糊强度", o.blur, Blur),
            ],
            Tab::Audio => {
                let mut cards = vec![flag(
                    "多声道动态范围压缩",
                    "保留 E-AC-3 / AC-3 音轨自带的压缩，重新解码时生效",
                    o.drc,
                    Drc,
                )];
                if neri_playback::player::EXCLUSIVE_OUTPUT_SUPPORTED {
                    cards.push(flag(
                        "独占输出",
                        "下次打开音频设备时生效",
                        o.exclusive,
                        Exclusive,
                    ));
                }
                cards
            }
            Tab::Storage => vec![
                card(
                    "缓存上限",
                    "内存和磁盘封面缓存各自的上限",
                    format!("{} MiB", LIMITS[o.limit]).into(),
                    false,
                    Limit,
                ),
                self.system_card(
                    29,
                    "缓存位置",
                    format!(
                        "{:.1} MiB · {}",
                        crate::artwork::disk::usage() as f64 / 1048576.,
                        o.location().unwrap_or_default().display()
                    ),
                    row()
                        .child(button("更改", false, Set(Cache(true)), cx))
                        .child(button("默认", false, Set(Cache(false)), cx)),
                ),
            ],
            Tab::Performance => vec![card(
                "日志级别",
                "文件日志",
                ["调试", "信息", "警告", "错误"][o.log_level].into(),
                false,
                Level,
            )],
            Tab::Downloads => {
                let mut v = vec![flag(
                    "跟随播放音质",
                    "新下载任务使用对应平台的播放音质",
                    o.follow,
                    Follow,
                )];
                v.push(flag(
                    "写入元数据",
                    "写入歌曲、歌手、专辑和可用歌词",
                    o.tags,
                    Tags,
                ));
                if o.tags {
                    v.push(flag(
                        "标准化歌词嵌入",
                        "将逐字歌词转换为普通 LRC",
                        o.standard_lrc,
                        Standard,
                    ))
                }
                v.push(self.system_card(
                    29,
                    "下载文件名格式",
                    o.template.clone(),
                    button("编辑", false, Action::Edit(input::Kind::DownloadName), cx),
                ));
                if !o.follow {
                    for (i, source) in sound::sources().iter().enumerate() {
                        let title = match source {
                            TrackSource::Netease => "网易云音乐",
                            TrackSource::Youtube => "YouTube Music",
                            _ => "哔哩哔哩",
                        };
                        v.push(card(
                            title,
                            "下载音质",
                            o.downloads.levels(source)[o.downloads.level(source)]
                                .0
                                .into(),
                            false,
                            Download(i),
                        ))
                    }
                }
                v
            }
            _ => vec![],
        }
    }
}
