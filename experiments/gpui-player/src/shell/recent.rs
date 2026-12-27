use super::*;
use chrono::{Local, TimeZone};
use std::time::Instant;

fn relative(now: i64, at: i64) -> String {
    if at <= 0 {
        return String::new();
    }
    let minutes = now.saturating_sub(at) / 60_000;
    match minutes {
        ..=0 => "刚刚".into(),
        1..=59 => format!("{minutes} 分钟前"),
        60..=1439 => format!("{} 小时前", minutes / 60),
        1440..=10079 => format!("{} 天前", minutes / 1440),
        _ => Local
            .timestamp_millis_opt(at)
            .single()
            .map(|t| t.format("%Y/%-m/%-d").to_string())
            .unwrap_or_default(),
    }
}

#[derive(gpui::IntoElement)]
struct LocalCover(PathBuf);

impl gpui::RenderOnce for LocalCover {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let frame = row()
            .flex_none()
            .size(px(44.))
            .justify_center()
            .rounded_lg()
            .bg(rgba(0x9999aa25));
        let Some(Ok(image)) = win.use_asset::<gpui::ImgResourceLoader>(&self.0.into(), cx) else {
            return frame.child(symbol(1, 20.).opacity(0.4));
        };
        // Start after decode, and restart when a recycled row gets different artwork.
        let start = win.use_keyed_state(("feed-art", image.id.0), cx, |_, _| Instant::now());
        let t = start.read(cx).elapsed().as_secs_f32() / 0.3;
        let opacity = if t < 1. {
            win.request_animation_frame();
            chrome::ease(t, [0.2, 0., 0., 1.])
        } else {
            1.
        };
        frame.child(
            div()
                .size_full()
                .opacity(opacity)
                .child(img(image).rounded_lg().size_full()),
        )
    }
}

// Like the Vue v-if, mount a fresh clock on play; seeking must not skip keyframes.
pub(super) fn equalizer(_seconds: f32, accent: u32) -> Div {
    div()
        .w(px(28.))
        .h(px(18.))
        .flex_none()
        .child(Equalizer(accent))
}

#[derive(gpui::IntoElement)]
struct Equalizer(u32);
impl gpui::RenderOnce for Equalizer {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let start = win.use_keyed_state("song-equalizer", cx, |_, _| Instant::now());
        let seconds = start.read(cx).elapsed().as_secs_f32();
        win.request_animation_frame();
        // Alternating 800 ms keyframes and stagger from styles/equalizer-bars.scss.
        let mut bars = row()
            .w(px(28.))
            .h(px(18.))
            .items_end()
            .justify_center()
            .gap(px(2.));
        for (i, initial) in [0.3, 0.6, 0.45].into_iter().enumerate() {
            let t = seconds - i as f32 * 0.2;
            let x = 1. - ((t / 0.8).rem_euclid(2.) - 1.).abs();
            let ease = |x| chrome::ease(x, [0.42, 0., 0.58, 1.]);
            let h = if t < 0. {
                initial
            } else if x < 0.5 {
                0.2 + 0.7 * ease(x * 2.)
            } else {
                0.9 - 0.6 * ease(x * 2. - 1.)
            };
            bars = bars.child(
                div()
                    .w(px(3.))
                    .h(px(18. * h))
                    .rounded_full()
                    .bg(rgb(self.0)),
            );
        }
        bars
    }
}
impl Shell {
    pub(super) fn recent_indices(&self) -> Vec<usize> {
        let indices: std::collections::HashMap<_, _> = self
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.url.as_str(), i))
            .collect();
        self.state
            .recent
            .iter()
            .filter_map(|url| indices.get(url.as_str()).copied())
            .collect()
    }
    // Search locates an entry; it never changes the playback queue.
    pub(super) fn recent_queue(&self, target: Option<usize>) -> (Vec<TrackInfo>, usize) {
        let all = self.recent_indices();
        let at = target
            .and_then(|id| all.iter().position(|&i| i == id))
            .unwrap_or(0);
        (
            all.into_iter().map(|i| self.tracks[i].clone()).collect(),
            at,
        )
    }
    pub(super) fn feed_header(
        &self,
        width: f32,
        title: &'static str,
        kind: input::Kind,
        show: bool,
        cx: &mut Context<Player>,
    ) -> Div {
        use super::Action::*;
        let editing = self.field.kind == Some(kind);
        let mut header = row()
            .h(px(48.))
            .flex_none()
            .gap(px(10.))
            .child(icon_button(
                42,
                false,
                Go(if self.page == Page::Recent {
                    self.recent_back
                } else {
                    self.detail_back
                }),
                cx,
            ))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(18.))
                    .child(title),
            )
            .child(div().flex_1());
        if editing || show {
            let search = row()
                .w(px((width * 0.32).clamp(180., 360.)))
                .h(px(36.))
                .gap_2()
                .px(px(14.))
                .rounded_full()
                .bg(rgba(0x9999aa22))
                .child(symbol(27, 18.));
            header = header.child(if editing {
                search
                    .child(self.field.view(self.focus.clone(), cx))
                    .child(button("关闭", false, Cancel, cx))
            } else {
                search
                    .cursor_text()
                    .child(div().opacity(0.65).child("搜索歌曲"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(Edit(kind), cx)),
                    )
            });
        }
        header
    }
    pub(super) fn recent_view(&self, width: f32, cx: &mut Context<Player>) -> Div {
        use super::Action::*;
        let editing = self.field.kind == Some(input::Kind::RecentFilter);
        let accent = self.state.accent();
        let header = self.feed_header(
            width,
            "最近播放",
            input::Kind::RecentFilter,
            !self.state.recent.is_empty(),
            cx,
        );
        let mut root = column()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .px(px((width * 0.032).clamp(18., 44.)))
            .gap_3()
            .child(header);
        if self.adding.is_some() || (!editing && self.field.kind.is_some()) {
            root = root.child(self.tools(cx))
        }
        if self.cloud.signed_in() {
            root = root.child(
                row()
                    .child(button("最近播放 · 本地", true, Go(Page::Recent), cx))
                    .child(button(
                        "云端最近播放",
                        false,
                        Load(cloud::Section::Recent),
                        cx,
                    ))
                    .child(button("听歌排行", false, Load(cloud::Section::Week), cx)),
            );
        }
        let count = self.visible.len();
        if count == 0 {
            return root.child(
                column()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(symbol(8, 48.).opacity(0.25))
                    .child(if editing {
                        "没有匹配的歌曲"
                    } else {
                        "还没有播放记录"
                    }),
            );
        }
        root = root
            .child(
                row()
                    .gap_2()
                    .child(library::hero_action(14, RecentAll, cx))
                    .child(library::hero_action(18, PlaylistShuffle, cx))
                    .when(self.batch.is_none(), |d| {
                        d.child(library::hero_action(43, Batch(batch::Op::Begin), cx))
                    })
                    .child(div().flex_1())
                    .child(library::hero_action(26, AskClearRecent, cx)),
            )
            .when(self.batch.is_some(), |d| {
                d.child(self.batch_toolbar(count, cx))
            });
        self.feed_rows(root, width, accent, cx)
    }
    pub(super) fn feed_rows(
        &self,
        root: Div,
        width: f32,
        accent: u32,
        cx: &mut Context<Player>,
    ) -> Div {
        use super::Action::*;
        let count = self.visible.len();
        let width = width - 2. * (width * 0.032).clamp(18., 44.);
        let wide = width >= 760.;
        let recent = self.page == Page::Recent;
        root.when(wide, |d| {
            d.child(song_row::header(
                width,
                self.batch.is_some(),
                true,
                Some(if recent {
                    "播放时间"
                } else {
                    "播放次数"
                }),
            ))
        })
        .child(locate::Tracks::new(
            self.page as usize,
            self.locate_index(None),
            accent,
            uniform_list(
                ("feed-tracks", self.page as usize),
                count,
                cx.processor(move |p, range: std::ops::Range<usize>, _, cx| {
                    let now = Local::now().timestamp_millis();
                    let s = p.shell.as_mut().unwrap();
                    range
                        .filter_map(|i| {
                            let key = *s.visible.get(i)?;
                            let track = s.tracks.get(key)?;
                            let artist = song_row::artist(&track.artist);
                            let album = song_row::album(&track.album);
                            let meta = match (artist.is_empty(), wide || album.is_empty()) {
                                (_, true) => artist.to_owned(),
                                (true, false) => album.to_owned(),
                                _ => format!("{artist} · {album}"),
                            };
                            let active = s.current.as_ref() == Some(&track.url);
                            let picking = s.batch.is_some();
                            let checked = s
                                .batch
                                .as_ref()
                                .is_some_and(|b| b.urls.contains(&track.url));
                            let index = if picking {
                                batch::indicator(checked, accent)
                            } else if let Some(a) =
                                p.audio.as_ref().filter(|a| active && a.engine.is_playing)
                            {
                                equalizer(a.raw as f32, accent)
                            } else {
                                div()
                                    .w(px(28.))
                                    .text_center()
                                    .opacity(0.65)
                                    .child((i + 1).to_string())
                            };
                            let cover = match &track.cover_url {
                                Some(path) if track.source == neri_model::TrackSource::Local => {
                                    div().flex_none().child(LocalCover(PathBuf::from(path)))
                                }
                                url => s.cloud.large_art(url.as_deref(), 44., cx),
                            };
                            let stamp = if s.page == Page::Recent {
                                relative(
                                    now,
                                    s.state.played_at.get(&track.url).copied().unwrap_or(0),
                                )
                            } else {
                                format!("{} 次", s.state.listening.plays(&track.url, s.page))
                            };
                            let body = row()
                                .gap(px(12.))
                                .text_size(px(14.))
                                .when(!picking, |r| menu::track(r, i, None, cx))
                                .w_full()
                                .h(px(56.))
                                .px(px(10.))
                                .rounded_lg()
                                .child(
                                    row()
                                        .gap(px(12.))
                                        .flex_1()
                                        .min_w_0()
                                        .cursor_pointer()
                                        .child(index)
                                        .child(cover)
                                        .child(
                                            column()
                                                .gap(px(2.))
                                                .flex_1()
                                                .min_w_0()
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .when(active, |d| {
                                                            d.text_color(rgb(accent))
                                                                .font_weight(FontWeight::SEMIBOLD)
                                                        })
                                                        .child(track.title.clone()),
                                                )
                                                .when(!meta.is_empty(), |d| {
                                                    d.child(
                                                        div()
                                                            .truncate()
                                                            .text_size(px(12.))
                                                            .opacity(0.65)
                                                            .child(meta),
                                                    )
                                                }),
                                        )
                                        .when(wide, |r| {
                                            r.child(
                                                div()
                                                    .w(px((width * 0.24).clamp(140., 320.)))
                                                    .flex_none()
                                                    .text_size(px(13.))
                                                    .truncate()
                                                    .opacity(0.65)
                                                    .child(album.to_owned()),
                                            )
                                        })
                                        .when(width > 480., |r| {
                                            r.child(
                                                div()
                                                    .w(px(60.))
                                                    .flex_none()
                                                    .truncate()
                                                    .text_right()
                                                    .text_size(px(11.))
                                                    .opacity(0.6)
                                                    .child(stamp),
                                            )
                                        })
                                        .child(
                                            div()
                                                .w(px(44.))
                                                .flex_none()
                                                .text_size(px(13.))
                                                .text_right()
                                                .opacity(0.7)
                                                .child(time(track.duration_ms)),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                                                if !picking
                                                    && !p
                                                        .shell
                                                        .as_ref()
                                                        .unwrap()
                                                        .state
                                                        .prefs
                                                        .play_click(e.click_count)
                                                {
                                                    return;
                                                }
                                                p.act(
                                                    if picking {
                                                        Batch(batch::Op::Toggle(i))
                                                    } else {
                                                        Play(i)
                                                    },
                                                    cx,
                                                )
                                            }),
                                        ),
                                );
                            let more = (!picking).then(|| {
                                row().gap(px(12.)).child(menu::more(i, None, cx)).when_else(
                                    recent,
                                    |d| {
                                        d.child(
                                            row()
                                                .size(px(32.))
                                                .rounded_full()
                                                .justify_center()
                                                .cursor_pointer()
                                                .hover(|d| d.bg(rgba(0x9999aa30)))
                                                .child(symbol(76, 18.))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |p, _, _, cx| {
                                                        p.act(Remove(i), cx)
                                                    }),
                                                ),
                                        )
                                    },
                                    |d| {
                                        d.child(song_row::heart(
                                            i,
                                            s.state.liked_url(&track.url),
                                            s.state.light,
                                            Like(i),
                                            cx,
                                        ))
                                    },
                                )
                            });
                            Some(div().h(px(56.)).child(song_row::SongRow {
                                key,
                                body,
                                more,
                                active: active || checked,
                                accent,
                            }))
                        })
                        .collect()
                }),
            )
            .w_full()
            .flex_1(),
        ))
    }
}

impl Player {
    pub(crate) fn removal_dialog(&self, cx: &Context<Self>) -> Option<Div> {
        use super::Action::*;
        let s = self.shell.as_ref()?;
        let (title, body, cancel, confirm, label) =
            if s.page == Page::Downloads && !s.files.pending.is_empty() {
                let target = if s.files.pending.len() == 1 {
                    format!(
                        "「{}」",
                        s.files.pending[0].0.file_name()?.to_string_lossy()
                    )
                } else {
                    format!("所选的 {} 个文件", s.files.pending.len())
                };
                (
                    "删除已下载的文件？",
                    format!("将从设备永久删除{target}。此操作无法撤销。"),
                    Files(downloads::Op::Dismiss),
                    Files(downloads::Op::Delete),
                    "删除",
                )
            } else if s.catalog.pending == Some(library::Op::ClearRecent) {
                (
                    "清空播放记录",
                    "确定要清空所有本地播放记录吗？此操作无法撤销。".to_owned(),
                    DismissClearRecent,
                    Catalog(library::Op::ClearRecent),
                    "清空",
                )
            } else {
                return None;
            };
        let ink = if s.state.light { 0x202027 } else { 0xf5f5fa };
        let danger = if s.state.light { 0xba1a1a } else { 0xffb4ab };
        let choice = |label: &'static str, action: Action, red: bool| {
            div()
                .rounded_full()
                .py_2()
                .px_5()
                .cursor_pointer()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(if red { danger } else { ink }))
                .hover(move |d| d.bg(rgba(if red { danger << 8 | 31 } else { 0x9999aa29 })))
                .child(label)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| {
                        cx.stop_propagation();
                        p.act(action, cx)
                    }),
                )
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .size_full()
                .occlude()
                .bg(rgba(0x00000080))
                .flex()
                .items_center()
                .justify_center()
                .on_any_mouse_down(cx.listener(move |p, _, _, cx| {
                    cx.stop_propagation();
                    p.act(cancel, cx)
                }))
                .child(
                    column()
                        .max_w_full()
                        .w(px(360.))
                        .rounded(px(28.))
                        .p_6()
                        .bg(rgb(s.state.card()))
                        .text_color(rgb(ink))
                        .text_size(px(14.))
                        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                        .child(
                            div()
                                .mb_3()
                                .text_size(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(div().line_height(px(21.)).opacity(0.75).child(body))
                        .child(
                            row()
                                .mt_5()
                                .gap_2()
                                .justify_end()
                                .child(choice("取消", cancel, false))
                                .child(choice(label, confirm, true)),
                        ),
                ),
        )
    }
}
impl Player {
    pub(super) fn verify_recent(&mut self, cx: &mut Context<Self>) {
        use super::Action::*;
        let second = self.item(1).unwrap().clone();
        let first = self.item(0).unwrap().url.clone();
        self.act(Edit(input::Kind::RecentFilter), cx);
        self.shell.as_mut().unwrap().field.value = "no-match-987654".into();
        self.refresh();
        assert!(self.shell.as_ref().unwrap().visible.is_empty());
        self.shell.as_mut().unwrap().field.value = second.title.clone();
        self.refresh();
        assert_eq!(self.shell.as_ref().unwrap().visible.len(), 1);
        self.act(Play(0), cx);
        let q = &self.audio.as_ref().unwrap().queue;
        assert_eq!(q.tracks.len(), 2);
        assert_eq!(q.tracks[0].url, first);
        assert_eq!(q.current().unwrap().url, second.url);
        self.act(Cancel, cx);
        assert_eq!(self.shell.as_ref().unwrap().visible.len(), 2);
        println!("PASS recent empty search -> filtered second track plays in full queue -> clear");
        let now = Local::now().timestamp_millis();
        assert_eq!(relative(now, now - 3600000), "1 小时前");
        assert_eq!(relative(now, now - 86400000), "1 天前");
        self.shell
            .as_mut()
            .unwrap()
            .state
            .played_at
            .insert(first, now - 3600000);
        println!("PASS recent relative timestamps at hour and day boundaries");
    }
}
