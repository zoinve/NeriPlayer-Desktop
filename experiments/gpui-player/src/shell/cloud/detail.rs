use super::*;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Detail {
    title: String,
    creator: String,
    description: String,
    cover: String,
    avatar: String,
    counts: String,
    generation: Arc<()>,
    images: HashMap<(String, u32), Option<Arc<RenderImage>>>,
    loading: usize,
}
impl Detail {
    pub(super) fn artist(&mut self, data: Option<&Value>, rows: &[Entry]) {
        let a = data
            .and_then(|d| d.pointer("/data/artist").or_else(|| d.get("artist")))
            .unwrap_or(&Value::Null);
        self.title = a["name"]
            .as_str()
            .or_else(|| rows.first().map(|r| r.artist.as_str()))
            .unwrap_or_default()
            .into();
        self.cover = a["cover"]
            .as_str()
            .or(a["picUrl"].as_str())
            .unwrap_or_default()
            .into();
        self.avatar = a["avatar"]
            .as_str()
            .or(a["img1v1Url"].as_str())
            .unwrap_or(&self.cover)
            .into();
        self.description = a["briefDesc"].as_str().unwrap_or_default().into();
        if let (Some(s), Some(n)) = (number(&a["musicSize"]), number(&a["albumSize"])) {
            self.counts = format!("{s} 首歌曲 · {n} 张专辑");
        }
    }
    pub(super) fn album(&mut self, a: &Value) {
        self.metadata(a);
        self.creator = a["artist"]["name"].as_str().unwrap_or_default().into();
        self.cover = a["picUrl"].as_str().unwrap_or_default().into();
        if let Some(date) = a["publishTime"]
            .as_i64()
            .and_then(chrono::DateTime::from_timestamp_millis)
        {
            self.creator
                .push_str(&format!(" · {}", date.format("%Y-%m-%d")));
        }
    }
    pub(super) fn art_ready(&self) -> bool {
        self.loading == 0 && self.images.values().any(Option::is_some)
    }
    pub(super) fn metadata(&mut self, v: &Value) {
        self.title = v["name"].as_str().unwrap_or_default().into();
        self.creator = v["creator"]["nickname"].as_str().unwrap_or_default().into();
        self.description = v["description"].as_str().unwrap_or_default().trim().into();
        self.cover = v["coverImgUrl"].as_str().unwrap_or_default().into();
    }
    pub(super) fn art(&mut self, url: Option<&str>, size: f32, cx: &mut Context<Player>) -> Div {
        self.shaped_art(url, size, false, cx)
    }
    fn shaped_art(
        &mut self,
        url: Option<&str>,
        size: f32,
        circle: bool,
        cx: &mut Context<Player>,
    ) -> Div {
        let large = size > 80.;
        let radius = px(if circle {
            size / 2.
        } else if large {
            20.
        } else {
            10.
        });
        let key = (
            url.unwrap_or_default().to_owned(),
            if large { 480 } else { 96 },
        );
        let image = self.images.get(&key).cloned().flatten();
        if !key.0.is_empty() && !self.images.contains_key(&key) && self.loading < 4 {
            if self.images.len() >= 128 {
                self.images.retain(|(_, size), _| *size > 96);
            }
            self.images.insert(key.clone(), None);
            self.loading += 1;
            let generation = self.generation.clone();
            cx.spawn(async move |this, cx| {
                let (url, pixels) = key.clone();
                let image = cx
                    .background_executor()
                    .spawn(async move { crate::artwork::thumbnail(&url, pixels) })
                    .await;
                let _ = this.update(cx, |p, cx| {
                    let d = &mut p.shell.as_mut().unwrap().cloud.detail;
                    if Arc::ptr_eq(&d.generation, &generation) {
                        d.loading -= 1;
                        d.images.insert(key, image);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        row()
            .flex_none()
            .size(px(size))
            .justify_center()
            .rounded(radius)
            .bg(rgba(0x9999aa25))
            .when(large && !circle, |d| d.shadow_md())
            .child(if let Some(image) = image {
                div()
                    .size_full()
                    .child(img(image).size_full().rounded(radius))
            } else {
                symbol(if large { 6 } else { 1 }, if large { 56. } else { 20. }).opacity(0.4)
            })
    }
}
impl Cloud {
    pub(in crate::shell) fn avatar_art(
        &mut self,
        url: Option<&str>,
        size: f32,
        cx: &mut Context<Player>,
    ) -> Div {
        self.detail.shaped_art(url, size, true, cx)
    }
    pub(in crate::shell) fn large_art(
        &mut self,
        url: Option<&str>,
        size: f32,
        cx: &mut Context<Player>,
    ) -> Div {
        self.detail.art(url, size, cx)
    }
    pub(in crate::shell) fn library_cover(&mut self, url: &str, cx: &mut Context<Player>) -> Div {
        self.detail.art(Some(url), 48., cx)
    }
    pub(in crate::shell) fn result_cover(
        &mut self,
        url: Option<&str>,
        cx: &mut Context<Player>,
    ) -> Div {
        self.detail.art(url, 42., cx)
    }
    pub(in crate::shell) fn covers_ready(&self) -> bool {
        self.detail.art_ready()
    }
    pub(in crate::shell) fn playlist(&self) -> bool {
        matches!(
            self.section,
            Some(
                Section::Playlist(_)
                    | Section::Artist(_)
                    | Section::ArtistAlbums(_)
                    | Section::Album(_)
            )
        )
    }
    pub(in crate::shell) fn detail_key(&self) -> u8 {
        match self.section {
            Some(Section::Artist(_)) => 203,
            Some(Section::ArtistAlbums(_)) => 204,
            Some(Section::Album(_)) => 205,
            _ => 200,
        }
    }
    pub(in crate::shell) fn detail_origin(&self) -> Option<Page> {
        self.origin.filter(|_| self.back.is_empty())
    }
    pub(in crate::shell) fn close_playlist(&mut self) {
        self.request += 1;
        self.section = None;
        self.rows.clear();
        self.message.clear();
        self.back.clear();
        self.origin = None;
        self.detail = Default::default();
    }
    fn filtered(&self, query: &str) -> Vec<usize> {
        let q = query.trim().to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                (q.is_empty()
                    || [&t.name, &t.artist, &t.album]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&q)))
                .then_some(i)
            })
            .collect()
    }
    pub(in crate::shell) fn verify_stats(&mut self) {
        assert!(!self.signed_in() && self.rows.is_empty());
        self.account = Some((1, "fixture".into()));
        self.rows=parse(&serde_json::json!({"weekData":[
            {"playCount":42,"song":{"id":42,"name":"Morning","ar":[{"name":"Native"}],"dt":15000}},
            {"playCount":19,"song":{"id":43,"name":"Evening","ar":[{"name":"Studio"}],"dt":12000}}
        ]}),"/weekData").unwrap();
        assert_eq!(self.filtered("STUDIO"), vec![1]);
        assert_eq!(self.rows[1].count, Some(19));
        assert!(self.section == Some(Section::Week));
        println!(
            "PASS stats signed-out guard, weekly fixture, filtered original rank 2 and 19 plays"
        );
    }
    pub(in crate::shell) fn test_album(&self) -> Option<Section> {
        if !self.covers_ready() {
            return None;
        }
        assert!(self.tracks().is_empty());
        let album = self.rows.iter().find(|r| r.count.unwrap_or(0) > 2)?;
        assert!(matches!(album.target, Some(Section::Album(_))));
        println!(
            "PASS artist albums: {} links excluded from playback, open {}",
            self.rows.len(),
            album.name
        );
        album.target
    }
    pub(in crate::shell) fn check_detail(&self) -> bool {
        if self.rows.len() < 2
            || self.detail.title.is_empty()
            || self.detail.loading > 0
            || self.detail.images.is_empty()
        {
            return false;
        }
        let i = self.rows.len() - 1;
        let matches = self.filtered(&self.rows[i].name);
        assert!(matches.contains(&i));
        assert_eq!(self.tracks()[i].id, self.rows[i].id.to_string());
        assert!(self.filtered("__neri_missing_9284__").is_empty());
        assert!(self.detail.images.values().any(Option::is_some));
        println!(
            "PASS detail {}: {} tracks, {} artwork entries, filtered index {}",
            self.detail.title,
            self.rows.len(),
            self.detail.images.len(),
            i
        );
        true
    }
}
impl Shell {
    pub(in crate::shell) fn stats_view(&self, width: f32, cx: &mut Context<Player>) -> Div {
        use crate::shell::Action::*;
        let c = &self.cloud;
        let mut root = column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_3()
            .px(px((width * 0.032).clamp(18., 44.)))
            .child(self.feed_header(
                width,
                "播放统计 · 网易云音乐",
                input::Kind::PlaylistFilter,
                !c.rows.is_empty(),
                cx,
            ));
        if !c.signed_in() {
            return root.child(
                column()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(symbol(36, 48.).opacity(0.35))
                    .child("登录网易云音乐后查看听歌排行")
                    .child(button("前往网易云音乐登录", true, Go(Page::Netease), cx)),
            );
        }
        let period = if c.section == Some(Section::All) {
            Section::All
        } else {
            Section::Week
        };
        root = root.child(
            row()
                .child(
                    row()
                        .rounded_full()
                        .gap_1()
                        .p_1()
                        .bg(rgba(0x9999aa22))
                        .children(self.state.glass_layer(20.))
                        .children(
                            [Section::Week, Section::All]
                                .into_iter()
                                .map(|v| button(v.title(), period == v, Load(v), cx)),
                        ),
                )
                .child(icon_button(38, false, Load(period), cx)),
        );
        if self.adding.is_some() {
            root = root.child(self.tools(cx))
        }
        if c.rows.is_empty() {
            return root.child(
                column()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .child(c.message.clone()),
            );
        }
        let indices = c.filtered(if self.field.kind == Some(input::Kind::PlaylistFilter) {
            &self.field.value
        } else {
            ""
        });
        if indices.is_empty() {
            return root.child("没有匹配的歌曲");
        }
        c.results(
            root.child(self.batch_toolbar(c.rows.len(), cx)),
            Some(indices),
            cx,
        )
    }
    pub(in crate::shell) fn detail_view(&mut self, width: f32, cx: &mut Context<Player>) -> Div {
        use crate::shell::Action::*;
        let mut root = column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px((width * 0.026)
                .clamp(18., 36.)
                .max((width - 1480.) / 2.)))
            .gap_2();
        let editing = self.field.kind == Some(input::Kind::PlaylistFilter);
        let mut search = row()
            .h(px(36.))
            .max_w(px(360.))
            .flex_1()
            .rounded_full()
            .px_3()
            .bg(rgba(0x9999aa22))
            .children(self.state.glass_layer(18.))
            .child(symbol(27, 18.));
        search = if editing {
            search
                .child(self.field.view(self.focus.clone(), cx))
                .child(button("关闭", false, Cancel, cx))
        } else {
            search
                .cursor_text()
                .child(div().opacity(0.65).child(match self.cloud.section {
                    Some(Section::ArtistAlbums(_)) => "搜索专辑",
                    Some(Section::Album(_)) => "搜索专辑内歌曲",
                    Some(Section::Artist(_)) => "搜索歌手单曲",
                    _ => "搜索歌单内歌曲",
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Edit(input::Kind::PlaylistFilter), cx)),
                )
        };
        root = root.child(
            row()
                .flex_none()
                .h(px(48.))
                .child(icon_button(42, false, PlaylistBack, cx))
                .child(search),
        );
        if !editing && self.field.kind.is_some() {
            root = root.child(self.tools(cx))
        }
        if self.batch.is_some() {
            root = root.child(self.batch_toolbar(self.cloud.song_count(), cx))
        }
        let c = &mut self.cloud;
        let section = c.section.unwrap();
        let artist = matches!(section, Section::Artist(_) | Section::ArtistAlbums(_));
        if c.rows.is_empty() && !artist {
            return root.child(
                row()
                    .justify_center()
                    .flex_1()
                    .child(c.message.clone())
                    .child(button("刷新", false, Load(section), cx)),
            );
        }
        let indices = c.filtered(if editing { &self.field.value } else { "" });
        if artist {
            if !editing && self.batch.is_none() && !c.detail.title.is_empty() {
                let d = &mut c.detail;
                let cover = d.cover.clone();
                let avatar = d.avatar.clone();
                let _ = d.art(Some(&cover), 240., cx);
                let _ = d.art(Some(&avatar), 64., cx);
                let banner = d.images.get(&(cover, 480)).cloned().flatten();
                let portrait = d.images.get(&(avatar, 96)).cloned().flatten();
                let media = div()
                    .rounded_t(px(28.))
                    .relative()
                    .h(px(if width < 700. { 164. } else { 240. }))
                    .bg(rgb(0x554a75))
                    .when_some(banner, |v, image| {
                        v.child(
                            img(image)
                                .absolute()
                                .inset_0()
                                .rounded_t(px(28.))
                                .size_full()
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded_t(px(28.))
                            .bg(linear_gradient(
                                180.,
                                linear_color_stop(rgba(0), 0.4),
                                linear_color_stop(rgba(0x0000008c), 1.),
                            )),
                    )
                    .child(
                        row()
                            .absolute()
                            .left(px(20.))
                            .bottom(px(16.))
                            .gap(px(14.))
                            .text_color(rgb(0xffffff))
                            .child(
                                div()
                                    .size(px(64.))
                                    .rounded_full()
                                    .shadow_md()
                                    .bg(rgb(0x6250a2))
                                    .when_some(portrait, |v, image| {
                                        v.child(
                                            img(image)
                                                .rounded_full()
                                                .size_full()
                                                .object_fit(ObjectFit::Cover),
                                        )
                                    }),
                            )
                            .child(
                                column()
                                    .child(
                                        div()
                                            .text_size(px(24.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(d.title.clone()),
                                    )
                                    .child(d.counts.clone()),
                            ),
                    );
                root = root.child(
                    column()
                        .flex_none()
                        .rounded(px(28.))
                        .overflow_hidden()
                        .bg(rgba(0x9999aa18))
                        .child(media)
                        .when(!d.description.is_empty(), |v| {
                            v.child(
                                div()
                                    .px_5()
                                    .my_3()
                                    .text_size(px(13.))
                                    .line_height(px(20.))
                                    .max_h(px(60.))
                                    .overflow_hidden()
                                    .child(d.description.clone()),
                            )
                        }),
                );
            }
            root = root.child(
                row()
                    .id("artist-nav")
                    .overflow_x_scroll()
                    .flex_none()
                    .child(c.nav(Page::Netease, cx))
                    .when(
                        c.song_count() > 0 && !editing && self.batch.is_none(),
                        |r| {
                            r.child(button("播放本页", true, PlayCloud(0), cx))
                                .child(icon_button(18, false, PlaylistShuffle, cx))
                                .child(button("多选", false, Batch(batch::Op::Begin), cx))
                        },
                    )
                    .child(icon_button(38, false, Load(section), cx)),
            );
        } else if !editing && self.batch.is_none() {
            let size = (width * 0.2).clamp(156., 232.);
            let text = (width * 0.034).clamp(24., 40.);
            let minutes = c.rows.iter().map(|r| r.ms).sum::<u64>() / 60000;
            let cover = c.detail.cover.clone();
            let art = c.detail.art(Some(&cover), size, cx);
            let mut info = column()
                .min_w_0()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(text))
                        .font_weight(FontWeight::BOLD)
                        .line_height(px(1.15 * text))
                        .max_h(px(2.3 * text))
                        .overflow_hidden()
                        .child(c.detail.title.clone()),
                )
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(c.detail.creator.clone()),
                )
                .child(div().text_size(px(13.)).opacity(0.7).child(format!(
                    "{} 首歌曲 · {} 小时 {} 分钟",
                    c.rows.len(),
                    minutes / 60,
                    minutes % 60
                )));
            if !c.detail.description.is_empty() {
                info = info.child(
                    div()
                        .text_size(px(13.))
                        .opacity(0.7)
                        .line_height(px(20.))
                        .max_h(px(40.))
                        .overflow_hidden()
                        .child(c.detail.description.clone()),
                );
            }
            info = info.child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        row()
                            .h(px(40.))
                            .px_4()
                            .rounded_full()
                            .bg(rgb(if self.state.light { 0x6250a2 } else { 0xc8baff }))
                            .text_color(rgb(if self.state.light { 0xffffff } else { 0x30234c }))
                            .cursor_pointer()
                            .child(symbol(14, 22.))
                            .child("播放全部")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|p, _, _, cx| p.act(PlayCloud(0), cx)),
                            ),
                    )
                    .child(icon_button(18, false, PlaylistShuffle, cx))
                    .child(icon_button(38, false, Load(section), cx))
                    .child(button("多选", false, Batch(batch::Op::Begin), cx)),
            );
            let hero = if width <= 560. {
                column().items_center().child(art).child(info)
            } else {
                row().items_end().child(art).child(info.flex_1())
            };
            root = root.child(
                hero.flex_none()
                    .gap(px((width * 0.03).clamp(20., 36.)))
                    .pt_3()
                    .pb_6()
                    .border_b_1()
                    .border_color(rgba(0x9999aa30)),
            );
        }
        if c.account.is_some() && matches!(section, Section::Playlist(_)) {
            root = root.child(c.management(cx))
        }
        if indices.is_empty() {
            return root.child("未找到匹配的歌曲");
        }
        c.results(root, Some(indices), cx)
    }
}
