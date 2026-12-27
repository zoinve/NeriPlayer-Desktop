use super::*;
impl Cloud {
    pub(in crate::shell) fn searching(&self) -> bool {
        self.section.is_some_and(Section::is_search)
    }
    pub(in crate::shell) fn search_loaded(&self) -> bool {
        self.searching() && !self.rows.is_empty() && self.detail.art_ready()
    }
}
impl Shell {
    pub(in crate::shell) fn record_search(&mut self, q: String) {
        if q.is_empty() || !self.state.remember_search {
            return;
        }
        self.state.search_history.retain(|old| old != &q);
        self.state.search_history.insert(0, q);
        self.state.search_history.truncate(20);
        self.save();
    }
    pub(in crate::shell) fn search_view(&self, width: f32, cx: &mut Context<Player>) -> Div {
        use crate::shell::Action::*;
        use explore::Provider;
        let c = &self.cloud;
        let video = self.page == Page::Explore;
        let yt = video && self.explore.provider.youtube();
        let query = if video { &self.explore.query } else { &c.query };
        let kind = if video {
            input::Kind::Explore
        } else {
            input::Kind::Cloud
        };
        let editing = self.field.kind == Some(kind);
        let surface = if self.state.light { 0xedecf2 } else { 0x26262c };
        let mut field = row()
            .flex_none()
            .gap(px(10.))
            .pl_4()
            .pr_2()
            .h(px(46.))
            .rounded_full()
            .bg(rgb(surface))
            .child(symbol(27, 22.));
        field = if editing {
            field
                .border_2()
                .border_color(rgb(if self.state.light { 0x6554a4 } else { 0xc8baff }))
                .shadow_md()
                .child(self.field.view(self.focus.clone(), cx))
                .child(icon_button(41, false, Submit, cx))
                .child(button("取消", false, Cancel, cx))
        } else {
            field
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .cursor_text()
                        .child(if query.is_empty() {
                            "搜索歌曲、歌手或专辑".into()
                        } else {
                            query.clone()
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| p.act(Edit(kind), cx)),
                        ),
                )
                .when(!query.is_empty(), |d| {
                    d.child(button("×", false, ClearCloudSearch, cx))
                })
        };
        let mut platforms = row()
            .rounded_full()
            .bg(rgb(surface))
            .gap(px(2.))
            .p(px(3.))
            .flex_none();
        for (name, action, selected) in [
            ("网易云音乐", NeteaseTab, !video),
            ("哔哩哔哩", VideoTab(Provider::Music), video && !yt),
            ("YouTube Music", VideoTab(Provider::Youtube), yt),
        ] {
            platforms = platforms.child(
                row()
                    .h(px(34.))
                    .pl_3()
                    .pr_4()
                    .text_size(px(13.))
                    .rounded_full()
                    .cursor_pointer()
                    .when(selected, |d| {
                        d.bg(rgb(if self.state.light { 0xffffff } else { 0x414149 }))
                            .shadow_sm()
                    })
                    .hover(|d| d.bg(rgba(0x9999aa30)))
                    .child(name)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| {
                            if !selected {
                                p.act(action, cx)
                            }
                        }),
                    ),
            );
        }
        let mut view = column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_4()
            .pt_6()
            .px(px((width * 0.026).clamp(18., 36.)))
            .child(
                row().child(icon_button(42, false, SearchBack, cx)).child(
                    div()
                        .text_size(px(32.))
                        .font_weight(FontWeight::BOLD)
                        .child("探索"),
                ),
            )
            .child(field)
            .child(
                row()
                    .id("search-platforms")
                    .flex_none()
                    .overflow_x_scroll()
                    .child(platforms),
            )
            .child(if video {
                self.explore.toolbar(cx)
            } else {
                row().gap_2().children(
                    [
                        Section::Search,
                        Section::FindLists,
                        Section::FindArtists,
                        Section::FindAlbums,
                    ]
                    .into_iter()
                    .map(|kind| button(kind.title(), c.section == Some(kind), Load(kind), cx)),
                )
            });
        if query.is_empty() && (!video || self.explore.show_history()) {
            if self.state.remember_search && !self.state.search_history.is_empty() {
                view = view
                    .child(row().child("搜索历史").child(button(
                        "清空",
                        false,
                        ClearSearchHistory,
                        cx,
                    )))
                    .child(
                        row().flex_wrap().children(
                            self.state
                                .search_history
                                .iter()
                                .enumerate()
                                .map(|(i, v)| button(v.clone(), false, SearchHistory(i), cx)),
                        ),
                    );
            }
            return view;
        }
        if video {
            return view;
        }
        if c.account.is_some() {
            view = view.child(c.management(cx))
        }
        if c.song_count() > 0 {
            view = view.child(self.batch_toolbar(c.song_count(), cx))
        }
        c.results(view.child(c.nav(Page::Netease, cx)), None, cx)
    }
}
