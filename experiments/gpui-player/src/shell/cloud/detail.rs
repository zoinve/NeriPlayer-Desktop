use super::*;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Detail {
    title: String,
    creator: String,
    description: String,
    pub(super) cover: String,
    avatar: String,
    counts: String,
    plays: String,
    generation: Arc<()>,
    images: HashMap<(String, u32), Option<Arc<RenderImage>>>,
    failed: Vec<(String, u32)>,
    loaded: HashMap<u64, std::time::Instant>,
    loading: usize,
}
#[derive(gpui::IntoElement)]
struct FadingCover(Arc<RenderImage>, Pixels, std::time::Instant);
impl gpui::RenderOnce for FadingCover {
    fn render(self, win: &mut Window, _: &mut App) -> impl IntoElement {
        let t = (self.2.elapsed().as_secs_f32() / 0.3).min(1.);
        if t < 1. {
            win.request_animation_frame()
        }
        div()
            .size_full()
            .opacity(chrome::ease(t, [0.2, 0., 0., 1.]))
            .child(img(self.0).size_full().rounded(self.1))
    }
}
impl Detail {
    pub(super) fn retry_missing(&mut self) {
        for key in self.failed.drain(..) {
            self.images.remove(&key);
        }
    }
    #[cfg(all(windows, debug_assertions))]
    pub(super) fn preview_counts(&self, lists: &[manage::Playlist]) -> Option<(usize, usize)> {
        let mut ready = 0;
        let mut total = 0;
        for list in lists
            .iter()
            .filter(|l| l.editable)
            .take(10)
            .filter(|l| !l.cover.is_empty())
        {
            total += 1;
            if self.images.get(&(list.cover.clone(), 96))?.is_some() {
                ready += 1;
            }
        }
        (self.loading == 0
            && self
                .loaded
                .values()
                .all(|at| at.elapsed().as_millis() > 350))
        .then_some((ready, total))
    }
    pub(super) fn retain_playlists(&mut self, lists: &[manage::Playlist]) {
        let urls: std::collections::HashSet<_> = lists.iter().map(|l| l.cover.as_str()).collect();
        self.images
            .retain(|(url, _), image| image.is_some() && urls.contains(url.as_str()));
        self.loaded
            .retain(|_, start| start.elapsed().as_secs_f32() < 0.3);
        // Ignore downloads started before this list refresh, including removed covers.
        self.generation = Arc::new(());
        self.failed.clear();
        self.loading = 0;
    }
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
            if !self.creator.is_empty() {
                self.creator.push_str(" · ")
            }
            self.creator.push_str(&date.format("%Y-%m-%d").to_string());
        }
    }
    pub(super) fn art_ready(&self) -> bool {
        self.loading == 0
            && self.images.values().any(Option::is_some)
            && self
                .loaded
                .values()
                .all(|at| at.elapsed().as_millis() >= 300)
    }
    pub(super) fn metadata(&mut self, v: &Value) {
        self.title = v["name"].as_str().unwrap_or_default().into();
        self.creator = v["creator"]["nickname"].as_str().unwrap_or_default().into();
        self.description = v["description"].as_str().unwrap_or_default().trim().into();
        self.cover = v["coverImgUrl"].as_str().unwrap_or_default().into();
        self.plays = match number(&v["playCount"]).unwrap_or_default() {
            0 => String::new(),
            n @ 1..=9999 => format!(" · {n}"),
            n => {
                let (unit, suffix) = if n >= 100_000_000 {
                    (100_000_000., "亿")
                } else {
                    (10_000., "万")
                };
                let value = format!("{:.1}", n as f64 / unit);
                format!(" · {}{suffix}", value.trim_end_matches(".0"))
            }
        };
    }
    pub(super) fn art(&mut self, url: Option<&str>, size: f32, cx: &mut Context<Player>) -> Div {
        self.shaped_art(url, size, false, false, if size > 80. { 6 } else { 1 }, cx)
    }
    pub(super) fn playlist_art(&mut self, url: &str, size: f32, cx: &mut Context<Player>) -> Div {
        self.shaped_art(Some(url), size, false, true, 6, cx)
    }
    pub(super) fn shaped_art(
        &mut self,
        url: Option<&str>,
        size: f32,
        circle: bool,
        library: bool,
        fallback: u8,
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
        self.load_art(&key, library, cx);
        let image = self.images.get(&key).cloned().flatten();
        row()
            .flex_none()
            .size(px(size))
            .justify_center()
            .rounded(radius)
            .bg(rgba(0x9999aa25))
            .when(large && !circle, |d| d.shadow_md())
            .child(if let Some(image) = image {
                if let Some(start) = self.loaded.get(&(image.id.0 as u64)) {
                    div().size_full().child(FadingCover(image, radius, *start))
                } else {
                    div()
                        .size_full()
                        .child(img(image).size_full().rounded(radius))
                }
            } else {
                symbol(fallback, if large { 56. } else { 20. }).opacity(0.4)
            })
    }
    fn load_art(&mut self, key: &(String, u32), library: bool, cx: &mut Context<Player>) {
        if !key.0.is_empty() && !self.images.contains_key(key) && self.loading < 4 {
            if !library && self.images.len() >= 128 {
                self.images.retain(|(_, size), _| *size > 96);
                self.loaded
                    .retain(|_, start| start.elapsed().as_secs_f32() < 0.3);
            }
            self.images.insert(key.clone(), None);
            self.loading += 1;
            let generation = self.generation.clone();
            let key = key.clone();
            cx.spawn(async move |this, cx| {
                let (url, pixels) = key.clone();
                let image = cx
                    .background_executor()
                    .spawn(async move { crate::artwork::thumbnail(&url, pixels) })
                    .await;
                let _ = this.update(cx, |p, cx| {
                    let c = &mut p.shell.as_mut().unwrap().cloud;
                    let d = if library {
                        &mut c.library_art
                    } else {
                        &mut c.detail
                    };
                    if Arc::ptr_eq(&d.generation, &generation) {
                        d.loading -= 1;
                        if let Some(image) = &image {
                            d.loaded
                                .insert(image.id.0 as u64, std::time::Instant::now());
                        } else if library {
                            d.failed.push(key.clone());
                        }
                        d.images.insert(key, image);
                        if library {
                            c.warm_picker_covers(cx);
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
}
impl Cloud {
    pub(super) fn set_playlists(&mut self, lists: Vec<manage::Playlist>, cx: &mut Context<Player>) {
        self.library_art.retain_playlists(&lists);
        self.lists = lists;
        self.warm_picker_covers(cx);
    }
    fn warm_picker_covers(&mut self, cx: &mut Context<Player>) {
        // Reserve two slots for visible library rows while warming the first picker screen.
        for list in self.lists.iter().filter(|l| l.editable).take(10) {
            if self.library_art.loading >= 2 {
                break;
            }
            self.library_art
                .load_art(&(list.cover.clone(), 96), true, cx);
        }
    }
    pub(in crate::shell) fn cached_thumbnail(&self, url: &str) -> Option<Arc<RenderImage>> {
        self.detail
            .images
            .get(&(url.to_owned(), 96))
            .cloned()
            .flatten()
    }
    pub(in crate::shell) fn avatar_art(
        &mut self,
        url: Option<&str>,
        size: f32,
        cx: &mut Context<Player>,
    ) -> Div {
        self.detail.shaped_art(url, size, true, false, 86, cx)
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
        self.pending = None;
        self.request += 1;
        self.section = None;
        self.rows.clear();
        self.message.clear();
        self.back.clear();
        self.origin = None;
        self.detail = Default::default();
    }
    pub(in crate::shell) fn filtered(&self, query: &str) -> Vec<usize> {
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
    pub(in crate::shell) fn preview_playlist(&mut self, image: Option<Arc<RenderImage>>) {
        self.section = Some(Section::Playlist(42));
        self.detail = Default::default();
        self.detail.metadata(&serde_json::json!({
            "name":"沿海公路 · 午后电台", "creator":{"nickname":"NeriPlayer"},
            "playCount":128500, "description":"沿着海岸线出发。\n第一站：港口与灯塔。\n第二站：穿过小镇。\n第三站：傍晚的车站。"
        }));
        self.rows = parse(&serde_json::json!({"songs":[
            {"id":42,"name":"午后","ar":[{"name":"Native"}],"al":{"name":"海边","picUrl":"fixture:cover"},"dt":183000},
            {"id":43,"name":"车站","ar":[{"name":"Unknown Artist"}],"al":{"name":"Unknown Album"},"dt":194000}
        ]}),"/songs").unwrap();
        for size in [96, 480] {
            self.detail
                .images
                .insert(("fixture:cover".into(), size), image.clone());
        }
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
#[derive(gpui::IntoElement)]
struct Description(String, usize, u32);
impl gpui::RenderOnce for Description {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self(text, lines, accent) = self;
        let state = win.use_keyed_state("cloud-description", cx, |_, _| {
            (String::new(), false, std::cell::Cell::new(false))
        });
        if state.read(cx).0 != text {
            state.update(cx, |s, _| {
                *s = (text.clone(), false, std::cell::Cell::new(false))
            });
        }
        let (_, expanded, overflow) = state.read(cx);
        let expanded = *expanded;
        let toggle = expanded || overflow.get();
        let measure = state.clone();
        let limit = px(lines as f32 * 20.);
        let body = div()
            .relative()
            .w_full()
            .text_size(px(13.))
            .opacity(0.7)
            .line_height(px(20.))
            .child(text)
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, win, cx| {
                        let overflow = bounds.size.height > limit + px(1.);
                        if measure.read(cx).2.replace(overflow) != overflow {
                            win.request_animation_frame();
                        }
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            );
        column()
            .w_full()
            .gap(px(2.))
            .child(
                div()
                    .w_full()
                    .max_h(if expanded { px(160.) } else { limit })
                    .overflow_hidden()
                    .id("description-body")
                    .when(expanded, |d| d.overflow_y_scroll())
                    .child(body),
            )
            .when(toggle, |d| {
                d.child(
                    row()
                        .cursor_pointer()
                        .text_color(rgb(accent))
                        .text_size(px(13.))
                        .child(if expanded {
                            "收起  ⌃"
                        } else {
                            "展开  ⌄"
                        })
                        .on_mouse_down(MouseButton::Left, move |_, win, cx| {
                            state.update(cx, |s, _| s.1 = !expanded);
                            win.refresh();
                        }),
                )
            })
    }
}
impl Shell {
    pub(in crate::shell) fn toggle_saved_cloud(&mut self, section: Section) {
        let c = &self.cloud;
        if c.section != Some(section) || c.detail.title.is_empty() {
            return;
        }
        let key = match section {
            Section::Playlist(id) => format!("netease:playlist:{id}"),
            Section::Album(id) => format!("netease:album:{id}"),
            _ => return,
        };
        let lists = &mut self.state.saved_playlists;
        if let Some(i) = lists.iter().position(|l| l.key == key) {
            lists.remove(i);
        } else {
            lists.insert(
                0,
                explore::creator::Snapshot {
                    key,
                    name: c.detail.title.clone(),
                    creator: c.detail.creator.clone(),
                    added: chrono::Utc::now().timestamp_millis(),
                    youtube: false,
                    cover: Some(c.detail.cover.clone())
                        .filter(|v| !v.is_empty())
                        .or_else(|| {
                            c.rows
                                .iter()
                                .find_map(|r| r.cover.clone().filter(|s| !s.is_empty()))
                        }),
                    tracks: c.tracks(),
                },
            );
        }
        self.save();
    }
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
                    .gap_3()
                    .when_some(c.loading_since, |d, at| {
                        d.child(Cloud::spinner(at, self.state.accent()))
                    })
                    .child(c.message.clone())
                    .when(c.loading_since.is_none(), |d| {
                        d.child(button("重新加载", true, Load(period), cx))
                    }),
            );
        }
        let indices = c.filtered(if self.field.kind == Some(input::Kind::PlaylistFilter) {
            &self.field.value
        } else {
            ""
        });
        let inner = width - 2. * (width * 0.032).clamp(18., 44.);
        root = root
            .child(
                row()
                    .gap_2()
                    .child(library::hero_action(14, PlayCloud(0), cx))
                    .child(library::hero_action(18, PlaylistShuffle, cx))
                    .when(self.batch.is_none(), |d| {
                        d.child(library::hero_action(43, Batch(batch::Op::Begin), cx))
                    }),
            )
            .when(self.batch.is_some(), |d| {
                d.child(self.batch_toolbar(c.rows.len(), cx))
            });
        if indices.is_empty() {
            return root.child("没有匹配的歌曲");
        }
        let locate = c.locate_song(
            &indices,
            self.current.as_deref(),
            self.batch.is_some(),
            self.state.accent(),
        );
        c.results(
            root.when(inner >= 760., |d| {
                d.child(song_row::header(
                    inner,
                    self.batch.is_some(),
                    c.liked.is_some(),
                    Some("播放次数"),
                ))
            }),
            Some(indices),
            Some(inner),
            locate,
            cx,
        )
    }
    pub(in crate::shell) fn detail_view(&mut self, width: f32, cx: &mut Context<Player>) -> Div {
        use crate::shell::Action::*;
        let mut root = column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(song_row::detail_inset(width)))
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
                .child(
                    self.field
                        .view(self.focus.clone(), cx)
                        .bg(transparent_black())
                        .p_0(),
                )
                .child(button("×", false, Cancel, cx))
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
        let toolbar = self
            .batch
            .is_some()
            .then(|| self.batch_toolbar(self.cloud.song_count(), cx));
        let c = &mut self.cloud;
        let section = c.section.unwrap();
        let artist = matches!(section, Section::Artist(_) | Section::ArtistAlbums(_));
        if c.rows.is_empty() && c.detail.title.is_empty() {
            return root.child(
                column()
                    .items_center()
                    .gap_3()
                    .justify_center()
                    .flex_1()
                    .when_some(c.loading_since, |d, at| {
                        d.child(Cloud::spinner(at, self.state.accent()))
                    })
                    .when(c.loading_since.is_none(), |d| {
                        d.child(symbol(28, 48.).opacity(0.3))
                    })
                    .child(div().opacity(0.7).child(c.message.clone()))
                    .when(c.loading_since.is_none(), |d| {
                        d.child(button("重试", false, Load(section), cx))
                    }),
            );
        }
        let indices = c.filtered(if editing { &self.field.value } else { "" });
        if artist {
            if !c.detail.title.is_empty() {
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
                            v.child(div().px_5().my_3().child(Description(
                                d.description.clone(),
                                3,
                                self.state.accent(),
                            )))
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
        } else {
            let size = (width * 0.2).clamp(156., 232.);
            let text = (width * 0.034).clamp(24., 40.);
            let duration = library::total_duration(c.rows.iter().map(|r| r.ms).sum());
            let cover = if c.detail.cover.is_empty() {
                c.rows
                    .iter()
                    .filter_map(|r| r.cover.as_deref())
                    .find(|url| !url.is_empty())
            } else {
                Some(c.detail.cover.as_str())
            }
            .map(str::to_owned);
            let art = c.detail.art(cover.as_deref(), size, cx);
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
                .when(!c.detail.creator.is_empty(), |d| {
                    d.child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(c.detail.creator.clone()),
                    )
                })
                .child(div().text_size(px(13.)).opacity(0.7).child(format!(
                    "{} 首歌曲 · {duration}{}",
                    c.rows.len(),
                    c.detail.plays
                )));
            if !c.detail.description.is_empty() {
                info = info.child(Description(
                    c.detail.description.clone(),
                    2,
                    self.state.accent(),
                ));
            }
            let saved = self
                .state
                .saved_playlists
                .iter()
                .any(|l| l.cloud_section() == Some(section));
            info = info.when(!c.detail.title.is_empty() || !c.rows.is_empty(), |info| {
                info.child(
                    row()
                        .flex_wrap()
                        .mt(px(14.))
                        .when(width <= 560., |d| d.justify_center())
                        .gap_2()
                        .children(c.subscription_action(cx))
                        .when(!c.rows.is_empty(), |r| {
                            r.child(library::hero_action(14, PlayCloud(0), cx))
                        })
                        .when(!c.detail.title.is_empty(), |r| {
                            r.child(
                                song_row::heart(
                                    usize::MAX - 12,
                                    saved,
                                    self.state.light,
                                    SaveCloudList(section),
                                    cx,
                                )
                                .size(px(40.))
                                .rounded_full()
                                .hover(|d| d.bg(rgba(0x9999aa30))),
                            )
                        })
                        .when(!c.rows.is_empty(), |r| {
                            r.child(library::hero_action(18, PlaylistShuffle, cx))
                                .child(library::hero_action(43, Batch(batch::Op::Begin), cx))
                        })
                        .children(c.playlist_actions(cx)),
                )
            });
            let hero = if width <= 560. {
                column()
                    .items_center()
                    .child(art)
                    .child(info.items_center())
            } else {
                row().items_end().child(art).child(info.flex_1())
            };
            root = root.child(
                hero.flex_none()
                    .gap(px((width * 0.03).clamp(20., 36.)))
                    .pt_3()
                    .pb(px(28.))
                    .border_b_1()
                    .border_color(rgba(0x9999aa30)),
            );
        }
        root = root.children(toolbar);
        if c.account.is_some()
            && matches!(section, Section::Playlist(_))
            && (c.pending.is_some() || c.writing || !c.notice.is_empty())
        {
            root = root.child(c.management(cx))
        }
        if indices.is_empty() {
            return root.child(row().flex_1().justify_center().opacity(0.65).child(
                if c.rows.is_empty() {
                    "暂无歌曲"
                } else {
                    "未找到匹配的歌曲"
                },
            ));
        }
        let inner = width - 2. * song_row::detail_inset(width);
        if inner >= 760. && c.rows.iter().all(|r| r.target.is_none()) {
            root = root.child(song_row::header(
                inner,
                self.batch.is_some(),
                c.liked.is_some(),
                None,
            ));
        }
        let locate = c.locate_song(
            &indices,
            self.current.as_deref(),
            self.batch.is_some(),
            self.state.accent(),
        );
        c.results(root, Some(indices), Some(inner), locate, cx)
    }
}
impl Cloud {
    fn locate_song(
        &self,
        indices: &[usize],
        current: Option<&str>,
        picking: bool,
        accent: u32,
    ) -> Option<(usize, u32)> {
        current
            .filter(|_| !picking)
            .and_then(|url| url.strip_prefix("netease:")?.parse::<u64>().ok())
            .and_then(|id| {
                indices
                    .iter()
                    .position(|&i| self.rows[i].target.is_none() && self.rows[i].id == id)
            })
            .map(|index| (index, accent))
    }
}
