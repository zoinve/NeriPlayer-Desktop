use super::super::Action::Catalog as Do;
use super::*;

pub(super) struct Artist {
    name: String,
    cover: Option<PathBuf>,
    tracks: Vec<usize>,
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
            if !t.artist.to_lowercase().contains(query) {
                continue;
            }
            let group = groups.entry(&t.artist).or_insert_with(|| Artist {
                name: t.artist.clone(),
                cover: None,
                tracks: vec![],
            });
            if group.cover.is_none() {
                group.cover = t.cover_url.as_ref().map(PathBuf::from);
            }
            group.tracks.push(i);
        }
        self.groups = groups.into_values().collect();
        if self.by_count {
            self.groups
                .sort_by_key(|a| std::cmp::Reverse(a.tracks.len()))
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
        if self.page == Page::Library {
            let search = row()
                .flex_none()
                .gap_2()
                .h(px(40.))
                .px(px(14.))
                .rounded_full()
                .bg(surface)
                .text_size(px(13.))
                .child(symbol(27, 19.));
            view = view.child(if self.field.kind == Some(Kind::Local) {
                search
                    .child(self.field.view(self.focus.clone(), cx))
                    .child(button("×", false, Cancel, cx))
            } else {
                search
                    .cursor_text()
                    .child(div().opacity(0.7).child(if self.catalog.grid() {
                        "搜索歌手"
                    } else {
                        "搜索歌曲、歌手或专辑"
                    }))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|p, _, _, cx| p.act(Edit(Kind::Local), cx)),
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
                        d.bg(rgba(0x9980ff29))
                            .border_1()
                            .border_color(rgba(0x9980ff99))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(|d| d.bg(rgba(0x9980ff38)))
                    .child(symbol(icon, 17.))
                    .child(label)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(action, cx)),
                    ),
            );
        }
        if artists && self.catalog.grid() {
            tabs = tabs.child(div().flex_1()).child(icon_button(
                39,
                self.catalog.sort_open,
                Do(Op::ArtistSort(None)),
                cx,
            ));
        }
        view = view.child(tabs);
        if artists && self.catalog.grid() && self.catalog.sort_open {
            view = view.child(row().gap_2().children(
                [(false, "按名称排序"), (true, "按歌曲数量排序")].map(|(mode, label)| {
                    button(
                        label,
                        mode == self.catalog.by_count,
                        Do(Op::ArtistSort(Some(mode))),
                        cx,
                    )
                }),
            ));
        }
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
                            let index = a.tracks[0];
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
                                            p.act(Do(Op::Focus(index, true)), cx)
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
                                                .bg(rgb(0x9274ee))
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
