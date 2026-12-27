use super::*;
use preferences::tr;
use std::{cell::RefCell, sync::Arc};

pub(super) struct Status<'a> {
    pub epoch: u64,
    pub name: Option<&'a str>,
    pub busy: bool,
    pub message: &'a str,
    pub image: Option<Arc<RenderImage>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Platform {
    Netease,
    Bili,
    Youtube,
}

impl Platform {
    fn status(self, shell: &Shell) -> Status<'_> {
        match self {
            Self::Netease => shell.cloud.account_status(),
            Self::Bili => shell.explore.account_status(),
            Self::Youtube => Status {
                epoch: 0,
                name: None,
                busy: false,
                message: "当前版本仅支持浏览音乐库",
                image: None,
            },
        }
    }
}

#[derive(gpui::IntoElement)]
struct Brand(Platform, u32);

impl RenderOnce for Brand {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let svg: &[u8] = match self.0 {
            Platform::Netease => include_bytes!("../../../../public/icons/ic_netease.svg"),
            Platform::Bili => include_bytes!("../../../../public/icons/ic_bilibili.svg"),
            Platform::Youtube => include_bytes!("../../../../public/icons/ic_youtube.svg"),
        };
        let key = SharedString::from(format!("account-brand-{}-{}", self.0 as u8, self.1));
        let image = win.use_keyed_state(key, cx, |_, _| {
            let mut pixels = crate::controls::svg_pixels(svg, 72);
            for pixel in pixels.pixels_mut() {
                pixel.0[..3].copy_from_slice(&self.1.to_be_bytes()[1..]);
            }
            crate::controls::texture(pixels)
        });
        img(image.read(cx).clone()).size(px(22.)).flex_none()
    }
}

#[derive(gpui::IntoElement)]
struct Hover(&'static str, u32, u32, f32, Div);

impl RenderOnce for Hover {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let motion = win.use_keyed_state(self.0, cx, |_, _| {
            (false, RefCell::new(chrome::Transition::default()))
        });
        let (over, fade) = motion.read(cx);
        let t = fade
            .borrow_mut()
            .sample(*over, 150., [0.25, 0.1, 0.25, 1.], win);
        self.4
            .id(self.0)
            .bg(rgb(appearance::mix(self.1, self.2, t * self.3)))
            .on_hover(move |over, win, cx| {
                motion.update(cx, |m, _| m.0 = *over);
                win.refresh();
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Prompt {
    Cookie,
    Logout,
}

impl Shell {
    fn platform_card(&self, platform: Platform, win: &mut Window, cx: &mut Context<Player>) -> Div {
        let (label, id, login, logout) = match platform {
            Platform::Netease => (
                "网易云音乐",
                "account-netease",
                Action::Login,
                Action::Logout,
            ),
            Platform::Bili => (
                "哔哩哔哩",
                "account-bili",
                Action::BiliLogin,
                Action::BiliLogin,
            ),
            Platform::Youtube => (
                "YouTube Music",
                "account-youtube",
                Action::Go(Page::YoutubeLibrary),
                Action::Go(Page::YoutubeLibrary),
            ),
        };
        let status = platform.status(self);
        let connected = status.name.is_some();
        let epoch = status.epoch;
        let busy = status.busy;
        let prompt = win.use_keyed_state(("account-prompt", platform as usize), cx, |_, _| {
            None::<(u64, Prompt)>
        });
        let pending = prompt
            .read(cx)
            .filter(|(e, kind)| {
                *e == epoch
                    && !busy
                    && match kind {
                        Prompt::Cookie => {
                            !connected && !self.smoke && !self.explore.account_status().busy
                        }
                        Prompt::Logout => connected,
                    }
            })
            .map(|(_, p)| p);
        let light = self.state.light;
        let fg = if light { 0x1d1d1f } else { 0xf2f2f5 };
        let muted = if light { 0x64636e } else { 0xaaa9b5 };
        let error = if light { 0xba1a1a } else { 0xffb4ab };
        let surface = self.state.card();
        let neutral = appearance::mix(surface, fg, 0.07);
        let (accent, ink) = appearance::button_colors(cx);
        let tone = if connected { accent } else { muted };
        let pill =
            |text: &'static str, bg: u32, color: u32, action: Option<Prompt>, execute: bool| {
                let prompt = prompt.clone();
                let key = SharedString::from(format!("{id}-{text}"));
                row()
                    .id(key)
                    .flex_none()
                    .h(px(32.))
                    .px(px(16.))
                    .rounded_full()
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(color))
                    .bg(rgb(bg))
                    .cursor_pointer()
                    .hover(move |d| d.bg(rgb(appearance::mix(bg, color, 0.1))))
                    .child(tr(text))
                    .on_click(cx.listener(move |player, _, _, cx| {
                        let Some(shell) = player.shell.as_mut() else {
                            return;
                        };
                        let current = platform.status(shell);
                        if current.epoch != epoch
                            || current.name.is_some() != connected
                            || current.busy != busy
                        {
                            return;
                        }
                        prompt.update(cx, |state, _| *state = action.map(|p| (epoch, p)));
                        cx.notify();
                        if !execute {
                            return;
                        }
                        if busy && platform == Platform::Netease {
                            // Invalidate polling without deleting a stored credential.
                            shell.cloud.logout();
                        } else if pending == Some(Prompt::Cookie) {
                            if !shell.smoke && !shell.explore.account_status().busy {
                                shell.cloud.login_from_clipboard(cx);
                            }
                        } else {
                            player.act(if connected { logout } else { login }, cx);
                        }
                    }))
            };
        let info = column()
            .flex_1()
            .min_w(px(94.))
            .child(div().truncate().text_size(px(14.)).child(tr(label)))
            .when_some(status.name, |d, name| {
                d.child(
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(rgb(muted))
                        .child(format!("{}{}", tr("已登录："), name)),
                )
            })
            .when(!status.message.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(muted))
                        .child(tr(status.message.to_owned())),
                )
            })
            .child(
                row()
                    .mt(px(7.))
                    .gap(px(5.))
                    .text_size(px(11.))
                    .text_color(rgb(tone))
                    .child(div().size(px(6.)).rounded_full().bg(rgb(tone)))
                    .child(tr(if connected { "已连接" } else { "未连接" })),
            );
        let mut actions = row().gap_2().flex_wrap();
        if platform == Platform::Youtube {
            actions = actions.child(pill("音乐库", neutral, fg, None, true));
        } else if busy {
            let spinner = div().relative().size(px(18.)).with_animation(
                ("account-spin", platform as usize),
                Animation::new(Duration::from_secs(1)).repeat(),
                move |d, t| {
                    let angle = t * std::f32::consts::TAU;
                    d.child(
                        div()
                            .absolute()
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(accent))
                            .left(px(6. + angle.cos() * 6.))
                            .top(px(6. + angle.sin() * 6.)),
                    )
                },
            );
            actions = actions
                .child(spinner)
                .child(pill("取消", neutral, fg, None, true));
        } else if connected {
            actions = actions
                .child(
                    row()
                        .size(px(32.))
                        .rounded_full()
                        .justify_center()
                        .bg(rgb(neutral))
                        .text_color(rgb(muted))
                        .child(symbol(36, 20.)),
                )
                .child(pill(
                    "退出登录",
                    surface,
                    error,
                    Some(Prompt::Logout),
                    false,
                ));
        } else {
            actions = actions.child(pill("登录", accent, ink, None, true));
            if platform == Platform::Netease && !self.smoke && !self.explore.account_status().busy {
                actions = actions.child(pill(
                    "Cookie 登录",
                    neutral,
                    fg,
                    Some(Prompt::Cookie),
                    false,
                ));
            }
        }
        let mut card = column().px(px(18.)).py(px(14.)).gap_3().child(
            row()
                .gap(px(14.))
                .flex_wrap()
                .child(Brand(platform, muted))
                .child(info)
                .when(pending.is_none(), |d| d.child(actions)),
        );
        if let Some(image) = status.image {
            card = card.child(
                row()
                    .justify_center()
                    .child(img(image).size(px(180.)))
                    .with_animation(
                        ("account-qr", platform as usize),
                        Animation::new(Duration::from_millis(200)),
                        |d, t| d.opacity(t),
                    ),
            );
        }
        if let Some(kind) = pending {
            let (message, ok, color, text) = match kind {
                Prompt::Cookie => (
                    "请复制网易云音乐的 Cookie，点击下方按钮从剪贴板读取并验证。",
                    "粘贴并登录",
                    accent,
                    ink,
                ),
                Prompt::Logout => (
                    "确认退出登录？退出后需要重新登录才能使用该平台的功能。",
                    "确认退出",
                    error,
                    if light { 0xffffff } else { 0x690005 },
                ),
            };
            card = card.child(
                column()
                    .gap_2()
                    .text_size(px(13.))
                    .child(tr(message))
                    .child(
                        row()
                            .justify_end()
                            .flex_wrap()
                            .child(pill("取消", neutral, fg, None, false))
                            .child(pill(ok, color, text, None, true)),
                    )
                    .with_animation(
                        ("account-confirm", platform as usize),
                        Animation::new(Duration::from_millis(180)),
                        |d, t| d.opacity(t),
                    ),
            );
        }
        div().child(Hover(id, surface, fg, 0.025, card))
    }

    pub(super) fn account_settings(&self, win: &mut Window, cx: &mut Context<Player>) -> Vec<Div> {
        let line = if self.state.light {
            0x15141e16
        } else {
            0xffffff14
        };
        let mut cards = column()
            .rounded(px(16.))
            .border_1()
            .border_color(rgba(line))
            .overflow_hidden();
        for platform in [Platform::Netease, Platform::Bili, Platform::Youtube] {
            cards = cards
                .child(self.platform_card(platform, win, cx))
                .child(div().ml(px(54.)).h(px(1.)).bg(rgba(line)));
        }
        cards = cards.child(self.system_card(
            3,
            "音乐服务器",
            "管理服务器账号与连接".into(),
            button("管理", false, Action::Go(Page::Server), cx),
        ));
        let available = self.cloud.signed_in();
        let sync = self.state.sync_history;
        let control = if available || sync {
            settings::toggle("account-history", sync, Action::HistorySync, cx)
        } else {
            div()
                .opacity(0.38)
                .child(settings::Switch("account-history".into(), false))
        };
        vec![
            column().gap_3()
                .child(div().text_size(px(13.)).opacity(0.7).child(tr("各平台账号独立登录，互不影响")))
                .child(cards),
            self.system_card(36, "记住登录", "在当前设备加密保存网易云登录信息".into(),
                settings::toggle("account-remember", self.state.remember, Action::Remember, cx)),
            column().mt_3().gap_2()
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(tr("播放记录同步")))
                .child(div().text_size(px(12.)).opacity(0.7).child(tr("把在 NeriPlayer 里的收听同步到平台账号，平台的听歌排行、周报和历史记录不会因此断档。默认关闭"))),
            self.system_card(8, "同步到网易云音乐", if available {
                "听满 1 秒后，切歌或播放结束时向网易云上报听歌记录"
            } else { "登录对应平台后才能开启" }.into(), control),
        ]
    }
}
