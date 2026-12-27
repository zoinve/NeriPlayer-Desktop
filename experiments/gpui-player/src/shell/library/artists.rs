use super::super::Action::Catalog as Do;
use super::*;
use std::time::Instant;

pub(super) struct CategoryFade {
    target: Option<Action>,
    start: Instant,
}

impl Shell {
    pub(in crate::shell) fn category_frame(
        &mut self,
        win: &mut Window,
    ) -> (Option<Action>, Option<f32>) {
        if !matches!(self.page, Page::Lists | Page::Library)
            || self.comments.open()
            || self.page == Page::Lists && self.selected.is_some()
            || self.page == Page::Library && self.catalog.focus.is_some()
        {
            self.catalog.category_fade = None;
        }
        let Some(fade) = &mut self.catalog.category_fade else {
            return (None, None);
        };
        let elapsed = fade.start.elapsed().as_secs_f32();
        if fade.target.is_none() && elapsed >= 0.2 {
            self.catalog.category_fade = None;
            return (None, None);
        }
        win.request_animation_frame();
        if fade.target.is_some() {
            if elapsed >= 0.12 {
                fade.start = Instant::now();
                return (fade.target.take(), Some(0.));
            }
            (
                None,
                Some(1. - chrome::ease(elapsed / 0.12, [0.42, 0., 1., 1.])),
            )
        } else {
            (None, Some(chrome::ease(elapsed / 0.2, [0., 0., 0.58, 1.])))
        }
    }
}

pub(super) struct Artist {
    pub(super) name: String,
    latest: i64,
    cover: Option<PathBuf>,
    tracks: Vec<usize>,
}

pub(super) fn names(raw: &str) -> Vec<&str> {
    static SEP: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)[/、,;&]|\b(?:feat|ft|vs)\b\.?").unwrap()
    });
    let mut seen = HashSet::new();
    let mut result: Vec<_> = SEP
        .split(song_row::artist(raw))
        .map(str::trim)
        .filter(|n| !n.is_empty() && seen.insert(n.to_lowercase()))
        .collect();
    if result.is_empty() {
        result.push("未知歌手");
    }
    result
}

impl Catalog {
    pub(in crate::shell) fn grid(&self) -> bool {
        self.artists && self.focus.is_none()
    }
    pub(in crate::shell) fn build_groups(
        &mut self,
        tracks: &[TrackInfo],
        visible: &[usize],
        query: &str,
    ) {
        let mut groups = std::collections::BTreeMap::new();
        for &i in visible {
            let t = &tracks[i];
            for name in names(&t.artist) {
                let group = groups.entry(name.to_lowercase()).or_insert_with(|| Artist {
                    name: name.into(),
                    latest: 0,
                    cover: None,
                    tracks: vec![],
                });
                if group.cover.is_none() {
                    group.cover = t
                        .cover_url
                        .as_ref()
                        .filter(|s| !s.is_empty())
                        .map(PathBuf::from);
                }
                group.latest = group.latest.max(t.added_at);
                group.tracks.push(i);
            }
        }
        self.groups = groups.into_values().collect();
        match self.artist_sort {
            0 => self
                .groups
                .sort_by_key(|a| std::cmp::Reverse(a.tracks.len())),
            2 => self.groups.sort_by_key(|a| std::cmp::Reverse(a.latest)),
            _ => {}
        }
        if !query.is_empty() {
            let rank = |a: &Artist| {
                if a.name.to_lowercase().contains(query) {
                    0
                } else if a
                    .tracks
                    .iter()
                    .any(|&i| tracks[i].title.to_lowercase().contains(query))
                {
                    1
                } else if a
                    .tracks
                    .iter()
                    .any(|&i| tracks[i].album.to_lowercase().contains(query))
                {
                    2
                } else {
                    3
                }
            };
            self.groups.sort_by_cached_key(rank);
            self.groups
                .truncate(self.groups.partition_point(|a| rank(a) < 3));
        }
        self.motion.clear();
        self.hovered = None;
    }
    pub(in crate::shell) fn artist_tracks(&self, i: usize) -> &[usize] {
        self.groups.get(i).map_or(&[], |a| a.tracks.as_slice())
    }
    pub(in crate::shell) fn artist_count(&self) -> usize {
        self.groups.len()
    }
}
impl Shell {
    pub(super) fn local_categories(&self, cx: &mut Context<Player>) -> Div {
        let mut view = column().gap_3().flex_none();
        let surface = rgb(if self.state.light { 0xedecf2 } else { 0x26262c });
        let accent = self.state.accent();
        if self.page == Page::Library || self.selected.is_none() {
            let kind = if self.page == Page::Lists {
                Kind::PlaylistFilter
            } else {
                Kind::Local
            };
            let search = row()
                .flex_none()
                .gap_2()
                .h(px(40.))
                .px(px(14.))
                .rounded_full()
                .bg(surface)
                .text_size(px(13.))
                .child(symbol(27, 19.));
            view = view.child(if self.field.kind == Some(kind) {
                search
                    .border_2()
                    .border_color(rgb(accent))
                    .child(
                        self.field
                            .view(self.focus.clone(), cx)
                            .bg(gpui::transparent_black())
                            .p_0(),
                    )
                    .child(button("×", false, Cancel, cx))
            } else {
                search
                    .cursor_text()
                    .child(div().opacity(0.7).child(if self.page == Page::Lists {
                        "搜索歌单"
                    } else if self.catalog.grid() {
                        "搜索歌手、歌曲或专辑"
                    } else {
                        "搜索歌曲、歌手或专辑"
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(Edit(kind), cx)),
                    )
            });
        }
        let artists = self.page == Page::Library && self.catalog.artists;
        let mut tabs = row().gap_2();
        for (label, icon, selected, action) in [
            ("歌单", 6, self.page == Page::Lists, Go(Page::Lists)),
            ("歌手", 36, artists, Do(Op::Artists(true))),
            (
                "本地文件",
                37,
                self.page == Page::Library && !artists,
                Do(Op::Artists(false)),
            ),
        ] {
            tabs = tabs.child(
                row()
                    .h(px(32.))
                    .pl(px(11.))
                    .pr(px(14.))
                    .gap(px(6.))
                    .rounded_full()
                    .text_size(px(13.))
                    .bg(surface)
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(rgba(accent << 8 | 36))
                            .border(px(1.5))
                            .border_color(rgba(accent << 8 | 153))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!selected, |d| d.hover(|d| d.bg(rgba(0x99999938))))
                    .child(symbol(icon, 17.))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| {
                            let catalog = &mut p.shell.as_mut().unwrap().catalog;
                            catalog.category_fade = (!selected).then(|| CategoryFade {
                                target: Some(action),
                                start: Instant::now(),
                            });
                            cx.notify();
                        }),
                    ),
            );
        }
        if artists && self.catalog.grid() {
            tabs = tabs.child(div().flex_1()).child(icon_button(
                82,
                self.catalog.show_artist_sort,
                Do(Op::ToggleArtistSort),
                cx,
            ));
            let mut options = row().gap_2().flex_none().h(px(32.));
            for (i, label) in ["按歌曲数量排序", "按名称排序", "按最近添加排序"]
                .into_iter()
                .enumerate()
            {
                options = options.child(
                    row()
                        .rounded_full()
                        .px(px(14.))
                        .h(px(30.))
                        .text_size(px(12.))
                        .cursor_pointer()
                        .bg(surface)
                        .when(self.catalog.artist_sort == i as u8, |d| {
                            d.bg(rgba(accent << 8 | 55))
                        })
                        .hover(|d| d.bg(rgba(0x99999940)))
                        .child(label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| p.act(Do(Op::ArtistSort(i as u8)), cx)),
                        ),
                );
            }
            return view.child(
                column()
                    .child(tabs)
                    .child(SortOptions(self.catalog.show_artist_sort, options)),
            );
        }
        view = view.child(tabs);
        view
    }
    pub(in crate::shell) fn artist_view(
        &self,
        width: f32,
        cx: &mut Context<Player>,
    ) -> impl IntoElement {
        let cols = (((width + 14.) / 138.).floor() as usize).max(1);
        let size = ((width + 14.) / cols as f32 - 14.).max(40.);
        uniform_list(
            "artist-grid",
            self.catalog.groups.len().div_ceil(cols),
            cx.processor(move |p, range: std::ops::Range<usize>, win, cx| {
                let s = p.shell.as_mut().unwrap();
                let c = &mut s.catalog;
                range
                    .map(|line| {
                        let mut grid = row().gap(px(14.)).h(px(size + 68.));
                        for i in line * cols..((line + 1) * cols).min(c.groups.len()) {
                            let a = &c.groups[i];
                            let active = c.hovered == Some(i);
                            let [lift, fade] = c.motion.entry(i).or_default();
                            let y = lift.sample(active, 200., [0.2, 0., 0., 1.], win);
                            let opacity = fade.sample(active, 160., [0.25, 0.1, 0.25, 1.], win);
                            let cover = div()
                                .size(px(size))
                                .rounded_full()
                                .overflow_hidden()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(rgb(if s.state.light { 0xedecf2 } else { 0x26262c }))
                                .child(symbol(36, 34.))
                                .when_some(a.cover.clone(), |d, path| {
                                    d.child(
                                        img(path)
                                            .rounded_full()
                                            .absolute()
                                            .inset_0()
                                            .size_full()
                                            .object_fit(ObjectFit::Cover),
                                    )
                                });
                            grid = grid.child(
                                column()
                                    .id(("artist", i))
                                    .w(px(size))
                                    .items_center()
                                    .cursor_pointer()
                                    .on_hover(cx.listener(move |p, hover: &bool, _, cx| {
                                        let c = &mut p.shell.as_mut().unwrap().catalog;
                                        if *hover {
                                            c.hovered = Some(i)
                                        } else if c.hovered == Some(i) {
                                            c.hovered = None
                                        }
                                        cx.notify();
                                    }))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, _, cx| {
                                            p.act(Do(Op::OpenArtist(i)), cx)
                                        }),
                                    )
                                    .child(
                                        div().relative().top(px(-2. * y)).child(cover).child(
                                            div()
                                                .absolute()
                                                .right(px(8.))
                                                .bottom(px(2. + 6. * y))
                                                .size(px(34. * (0.9 + 0.1 * y)))
                                                .rounded_full()
                                                .bg(rgb(s.state.accent()))
                                                .text_color(rgb(0xffffff))
                                                .opacity(opacity)
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .child(symbol(14, 20.))
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |p, _, _, cx| {
                                                        cx.stop_propagation();
                                                        p.act(Do(Op::PlayArtist(i)), cx);
                                                    }),
                                                ),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .mt_2()
                                            .w_full()
                                            .truncate()
                                            .text_center()
                                            .text_size(px(13.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(if a.name.is_empty() {
                                                "未知歌手".into()
                                            } else {
                                                a.name.clone()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .opacity(0.68)
                                            .text_size(px(12.))
                                            .child(format!("{} 首歌曲", a.tracks.len())),
                                    ),
                            );
                        }
                        grid
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .min_h_0()
    }
}

#[derive(gpui::IntoElement)]
struct SortOptions(bool, Div);
impl gpui::RenderOnce for SortOptions {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let motion = win.use_keyed_state("artist-sort-collapse", cx, |_, _| {
            std::cell::RefCell::new(chrome::Transition::default())
        });
        let t = motion
            .read(cx)
            .borrow_mut()
            .sample(self.0, 240., [0.2, 0., 0., 1.], win);
        column()
            .flex_none()
            .h(px(44. * t))
            .overflow_hidden()
            .opacity(t)
            .when(t > 0., |d| d.child(self.1.mt(px(8. + 4. * t))))
    }
}
