use super::*;
use chrono::{Local, TimeZone};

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

// Same alternating 800 ms keyframes and stagger as styles/equalizer-bars.scss.
fn equalizer(seconds: f32, accent: u32) -> Div {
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
                .bg(rgb(accent)),
        );
    }
    bars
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
        root = root.child(if self.batch.is_some() {
            self.batch_toolbar(count, cx)
        } else {
            row()
                .gap_2()
                .child(
                    row()
                        .gap(px(6.))
                        .h(px(40.))
                        .pl_4()
                        .pr(px(22.))
                        .rounded_full()
                        .bg(rgb(accent))
                        .text_color(rgb(if self.state.light { 0xffffff } else { 0x27195a }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .hover(|d| d.opacity(0.88))
                        .child(symbol(14, 22.))
                        .child("播放全部")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, _, cx| p.act(RecentAll, cx)),
                        ),
                )
                .child(icon_button(18, false, PlaylistShuffle, cx))
                .child(button("多选", false, Batch(batch::Op::Begin), cx))
                .child(self.confirm_button(library::Op::ClearRecent, "清空本地记录", cx))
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
        root.child(
            uniform_list(
                ("feed-tracks", self.page as usize),
                count,
                cx.processor(move |p, range: std::ops::Range<usize>, win, cx| {
                    let now = Local::now().timestamp_millis();
                    let s = p.shell.as_mut().unwrap();
                    range
                        .filter_map(|i| {
                            let track = s.tracks.get(*s.visible.get(i)?)?;
                            let active = s.current.as_ref() == Some(&track.url);
                            let picking = s.batch.is_some();
                            let checked = s
                                .batch
                                .as_ref()
                                .is_some_and(|b| b.urls.contains(&track.url));
                            let index = if picking {
                                div().w(px(28.)).child(if checked { "☑" } else { "☐" })
                            } else if let Some(a) =
                                p.audio.as_ref().filter(|a| active && a.engine.is_playing)
                            {
                                win.request_animation_frame();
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
                                    div()
                                        .flex_none()
                                        .size(px(44.))
                                        .child(img(PathBuf::from(path)).rounded_lg().size_full())
                                }
                                url => s.cloud.result_cover(url.as_deref(), cx),
                            };
                            let stamp = if s.page == Page::Recent {
                                relative(
                                    now,
                                    s.state.played_at.get(&track.url).copied().unwrap_or(0),
                                )
                            } else {
                                format!("播放 {} 次", s.state.listening.plays(&track.url, s.page))
                            };
                            Some(
                                row()
                                    .group("recent-row")
                                    .when(!picking, |r| menu::track(r, i, None, cx))
                                    .w_full()
                                    .h(px(56.))
                                    .px(px(10.))
                                    .rounded_lg()
                                    .when(active || checked, |r| r.bg(rgba(0x9070ec20)))
                                    .hover(|r| r.bg(rgba(0x9999aa22)))
                                    .child(
                                        row()
                                            .flex_1()
                                            .min_w_0()
                                            .cursor_pointer()
                                            .child(index)
                                            .child(cover)
                                            .child(
                                                column()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .child(
                                                        div()
                                                            .truncate()
                                                            .when(active, |d| {
                                                                d.text_color(rgb(accent))
                                                            })
                                                            .child(track.title.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .truncate()
                                                            .text_size(px(12.))
                                                            .opacity(0.65)
                                                            .child(track.artist.clone()),
                                                    ),
                                            )
                                            .when(width > 1000., |r| {
                                                r.child(
                                                    div()
                                                        .flex_1()
                                                        .truncate()
                                                        .opacity(0.65)
                                                        .child(track.album.clone()),
                                                )
                                            })
                                            .when(width > 720., |r| {
                                                r.child(
                                                    div()
                                                        .w(px(96.))
                                                        .text_right()
                                                        .text_size(px(12.))
                                                        .opacity(0.6)
                                                        .child(stamp),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .w(px(54.))
                                                    .text_right()
                                                    .opacity(0.7)
                                                    .child(time(track.duration_ms)),
                                            )
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(move |p, _, _, cx| {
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
                                    )
                                    .when(!picking, |r| {
                                        r.child(
                                            row()
                                                .gap_1()
                                                .opacity(0.)
                                                .group_hover("recent-row", |d| d.opacity(1.))
                                                .when(
                                                    matches!(
                                                        track.source,
                                                        neri_model::TrackSource::Netease
                                                            | neri_model::TrackSource::Bilibili
                                                    ),
                                                    |d| {
                                                        d.child(button(
                                                            "评论",
                                                            false,
                                                            Thread(comments::Op::Track(i)),
                                                            cx,
                                                        ))
                                                    },
                                                )
                                                .child(icon_button(
                                                    7,
                                                    s.state.favorites.contains(&track.url),
                                                    Like(i),
                                                    cx,
                                                ))
                                                .child(icon_button(21, false, Add(Some(i)), cx))
                                                .child(icon_button(23, false, Remove(i), cx)),
                                        )
                                    }),
                            )
                        })
                        .collect()
                }),
            )
            .w_full()
            .flex_1(),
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
