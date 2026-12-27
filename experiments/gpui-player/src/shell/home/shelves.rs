use super::*;
use std::collections::HashMap;
mod full;
mod youtube;
pub(in crate::shell) use full::Full;

#[derive(Clone)]
struct List {
    action: Action,
    title: String,
    cover: String,
}
#[derive(Default, Clone)]
struct Shelf {
    title: String,
    period: u64,
    fetched: Option<Instant>,
    songs: Vec<TrackInfo>,
    lists: Vec<List>,
    start: usize,
    moved: Option<(Instant, f32)>,
    loaded: bool,
}
fn songs(id: usize) -> bool {
    matches!(id, 2 | 5..=8 | RANK | HOT | RECENT | LOCAL)
}
impl Shelf {
    fn parse(id: usize, data: serde_json::Value) -> Self {
        Self::parse_limit(id, &data, 30)
    }
    fn parse_limit(id: usize, data: &serde_json::Value, limit: usize) -> Self {
        let mut s = Self {
            loaded: true,
            ..Default::default()
        };
        if songs(id) || id == 1 {
            s.songs = cloud::Cloud::home_tracks_limit(data, limit);
        } else {
            let mut seen = HashSet::new();
            s.lists = [
                "/result",
                "/recommend",
                "/playlists",
                "/data/playlists",
                "/data/list",
            ]
            .into_iter()
            .find_map(|p| data.pointer(p)?.as_array())
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let id = v["id"]
                    .as_u64()
                    .or_else(|| v["id"].as_str()?.parse().ok())?;
                let title = v["name"].as_str()?.trim();
                if id == 0 || title.is_empty() || !seen.insert(id) {
                    return None;
                }
                let cover = ["picUrl", "coverImgUrl", "coverUrl"]
                    .into_iter()
                    .find_map(|k| v[k].as_str().filter(|s| !s.is_empty()))
                    .unwrap_or_default();
                Some(List {
                    action: Action::Load(cloud::Section::Playlist(id)),
                    title: title.into(),
                    cover: cover.into(),
                })
            })
            .take(limit)
            .collect();
        }
        s
    }
    fn len(&self) -> usize {
        self.songs.len() + self.lists.len()
    }
}
#[derive(Default)]
pub(in crate::shell) struct Browse {
    yt: youtube::Catalog,
    pub(super) library_dirty: bool,
    initialized: bool,
    original: bool,
    probe_rank: bool,
    alternate: Option<Shelf>,
    glide: chrome::Transition,
    generation: Arc<()>,
    logged: bool,
    sections: HashMap<usize, Shelf>,
    images: HashMap<(String, u32), Option<Arc<RenderImage>>>,
    loaded_images: std::collections::VecDeque<(String, u32)>,
    loading: usize,
    fetching: usize,
    pub(super) hovered: Option<(usize, usize)>,
    motion: HashMap<(usize, usize), [chrome::Transition; 3]>,
}
impl Browse {
    pub(super) fn rank(&mut self, original: bool) {
        if self.original == original {
            return;
        }
        self.probe_rank = false;
        self.original = original;
        let old = self.sections.remove(&RANK);
        if let Some(mut next) = self.alternate.take() {
            next.moved = Some((Instant::now(), if original { 1. } else { -1. }));
            self.sections.insert(RANK, next);
        }
        self.alternate = old;
    }
    pub(super) fn retry(&mut self, id: usize) {
        if self.sections.get(&id).is_some_and(|s| s.loaded) {
            self.sections.remove(&id);
        }
    }
    fn replace_library(&mut self, id: usize, mut shelf: Shelf) {
        if let Some(old) = self.sections.remove(&id)
            && old.start < shelf.len()
        {
            shelf.start = old.start
        }
        if shelf.len() > 0 {
            shelf.loaded = true;
            self.sections.insert(id, shelf);
        }
    }
    pub(super) fn ready(&self) -> bool {
        !self.yt.busy
            && !(self.yt.started && self.yt.dirty)
            && self.fetching == 0
            && self.loading == 0
            && !self.sections.is_empty()
    }
    pub(super) fn page(&mut self, id: usize, start: usize) {
        if let Some(s) = self.sections.get_mut(&id)
            && start < s.len()
        {
            s.moved = Some((Instant::now(), if start > s.start { 1. } else { -1. }));
            s.start = start;
            self.hovered = None;
        }
    }
    pub(super) fn tracks(&self, id: usize) -> Option<Vec<TrackInfo>> {
        Some(self.sections.get(&id)?.songs.clone())
    }
    pub(super) fn art(&mut self, url: &str, size: f32, zoom: f32, cx: &mut Context<Player>) -> Div {
        let pixels = if size < 60. { 96 } else { 320 };
        let key = (url.to_owned(), pixels);
        let image = self.images.get(&key).cloned().flatten();
        if !url.is_empty() && self.loading < 4 && !self.images.contains_key(&key) {
            self.loading += 1;
            self.images.insert(key.clone(), None);
            let generation = self.generation.clone();
            cx.spawn(async move |this, cx| {
                let url = key.0.clone();
                let image = cx
                    .background_executor()
                    .spawn(async move { crate::artwork::thumbnail(&url, pixels) })
                    .await;
                let _ = this.update(cx, |p, cx| {
                    let s = p.shell.as_mut().unwrap();
                    let limit = s.state.prefs.bytes();
                    let b = &mut s.home.browse;
                    if Arc::ptr_eq(&generation, &b.generation) {
                        if let Some(slot) = b.images.get_mut(&key) {
                            b.loaded_images.push_back(key);
                            *slot = image
                        }
                        b.trim(limit);
                        b.loading -= 1;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        row()
            .flex_none()
            .size(px(size))
            .rounded(px(if pixels == 96 { 11. } else { 16. }))
            .overflow_hidden()
            .bg(rgba(0x9988cc30))
            .justify_center()
            .when_some(image.clone(), |d, i| {
                d.child(
                    img(i)
                        .flex_none()
                        .size(px(size * (1. + 0.05 * zoom)))
                        .rounded(px(if pixels == 96 { 11. } else { 16. })),
                )
            })
            .when(image.is_none(), |d| d.child(symbol(1, 20.)))
    }
    pub(in crate::shell) fn cache_bytes(&self) -> u64 {
        self.images
            .iter()
            .filter(|(_, img)| img.is_some())
            .map(|((_, size), _)| u64::from(*size).pow(2) * 4)
            .sum()
    }
    pub(in crate::shell) fn clear_cache(&mut self) {
        self.loaded_images.clear();
        self.images.clear()
    }
    pub(in crate::shell) fn trim(&mut self, limit: u64) {
        let mut used = self.cache_bytes();
        while used > limit || self.loaded_images.len() > 4096 {
            let Some(key) = self.loaded_images.pop_front() else {
                break;
            };
            if self.images.remove(&key).flatten().is_some() {
                used = used.saturating_sub(u64::from(key.1).pow(2) * 4)
            }
        }
    }
    fn section(
        &mut self,
        id: usize,
        width: f32,
        boxed: bool,
        probe: Option<&motion::RowProbe>,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Div {
        let mut s = self.sections.remove(&id).unwrap();
        let tracks = songs(id) || !s.songs.is_empty();
        let card = (width * 0.14).clamp(140., 184.);
        let inner = width - if boxed { 28. } else { 0. };
        let rows = if boxed { 5 } else { 4 };
        let cols = if !tracks {
            ((width + 20.) / (card + 20.)).floor().max(1.) as usize
        } else if inner >= 1280. && s.len() > 12 {
            4
        } else if inner >= 880. {
            3
        } else if inner >= 560. {
            2
        } else {
            1
        };
        let count = if tracks { cols * rows } else { cols };
        // Resizing may expose more columns than the previous last page held.
        s.start = s.start.min(s.len().saturating_sub(count));
        let start = s.start;
        let mut subhead = None;
        let mut head = row().gap_1().child(
            div()
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::BOLD)
                .text_size(px(if boxed { 16. } else { 19. }))
                .child(
                    BLOCKS
                        .get(id)
                        .map_or_else(|| s.title.clone(), |e| e.1.into()),
                ),
        );
        if id == RANK {
            let f = self
                .glide
                .sample(self.original, 260., [0.2, 0., 0., 1.], win);
            let probe = self.probe_rank;
            let tabs = row()
                .relative()
                .flex_none()
                .w(px(114.))
                .h(px(30.))
                .rounded_full()
                .bg(rgba(0x9999aa20))
                .gap_0()
                .child(
                    div()
                        .absolute()
                        .left(px(2. + 55. * f))
                        .top(px(2.))
                        .w(px(55.))
                        .h(px(26.))
                        .rounded_full()
                        .bg(rgba(0xac96ff55)),
                )
                .children(
                    ["热门榜", "原创榜"]
                        .into_iter()
                        .enumerate()
                        .map(|(n, label)| {
                            row()
                                .justify_center()
                                .flex_1()
                                .h_full()
                                .text_size(px(12.))
                                .cursor_pointer()
                                .child(label)
                                .when(probe && n == 1, |d| {
                                    d.relative()
                                        .child(
                                            canvas(
                                                |_, _, _| (),
                                                |b: Bounds<Pixels>, _, _, _| {
                                                    println!(
                                                        "DRAG_READY {} {}",
                                                        f32::from(b.origin.x) + 28.,
                                                        f32::from(b.origin.y) + 15.
                                                    )
                                                },
                                            )
                                            .absolute()
                                            .inset_0()
                                            .size_full(),
                                        )
                                        .on_mouse_move(|_, _, _| println!("DRAG_HOVER"))
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |p, _, _, cx| {
                                        p.act(Action::Home(Op::Rank(n == 1)), cx)
                                    }),
                                )
                        }),
                );
            if inner < 390. {
                subhead = Some(tabs);
            } else {
                head = head.child(tabs);
            }
            if s.period > 0 && inner > 445. {
                head = head.child(
                    div()
                        .text_size(px(11.))
                        .opacity(0.65)
                        .child(format!("第 {} 期", s.period)),
                )
            }
        }
        if let Some(page) = match id {
            RECENT => Some(Page::Recent),
            LOCAL => Some(Page::Library),
            FOLDERS => Some(Page::BiliLibrary),
            LISTS => Some(Page::Netease),
            _ => None,
        } {
            head = head.child(icon_button(41, false, Action::Go(page), cx));
        }
        if matches!(id, 6 | 9..=13) {
            head = head.child(icon_button(41, false, Action::Home(Op::Full(id)), cx));
        }
        let playlist = match id {
            2 => 3136952023,
            5 => 19723756,
            7 => 3778678,
            8 => 3779629,
            _ => 0,
        };
        if playlist != 0 {
            head = head.child(icon_button(
                41,
                false,
                Action::Load(cloud::Section::Playlist(playlist)),
                cx,
            ));
        }
        head = head.child(div().flex_1());
        if s.len() > count || start > 0 {
            for (icon, next, enabled) in [
                (42, start.saturating_sub(1) / count * count, start > 0),
                (
                    41,
                    (start + count).min(s.len().saturating_sub(count)),
                    start + count < s.len(),
                ),
            ] {
                head = head.child(if enabled {
                    icon_button(icon, false, Action::Home(Op::Page(id, next)), cx)
                } else {
                    row()
                        .w(px(32.))
                        .justify_center()
                        .opacity(0.3)
                        .child(symbol(icon, 20.))
                });
            }
        }
        if !s.songs.is_empty() {
            head = head.child(icon_button(14, true, Action::Home(Op::Song(id, 0)), cx))
        }
        let mut body = row().items_start().gap(px(20.)).min_w_0();
        if let Some((time, dir)) = s.moved {
            let t = time.elapsed().as_secs_f32() / 0.3;
            if t < 1. {
                win.request_animation_frame();
                let f = chrome::ease(t, [0.2, 0., 0., 1.]);
                body = body.relative().left(px(dir * 32. * (1. - f))).opacity(f);
            }
        }
        if s.loaded && s.len() == 0 {
            body = body.child(button(
                "加载失败，点击重试",
                false,
                Action::Home(Op::Retry(id)),
                cx,
            ));
        } else if tracks {
            for col in 0..cols {
                let mut group = column().flex_1().min_w_0();
                for i in start + col * rows..start + (col + 1) * rows {
                    let mut line = row().h(px(60.)).px(px(8.)).rounded_lg().min_w_0();
                    if let Some(t) = s.songs.get(i) {
                        line =
                            line.cursor_pointer()
                                .child(
                                    if t.source == neri_model::TrackSource::Local
                                        && let Some(path) = &t.cover_url
                                    {
                                        div().size(px(44.)).flex_none().child(
                                            img(PathBuf::from(path)).size(px(44.)).rounded_lg(),
                                        )
                                    } else {
                                        self.art(
                                            t.cover_url.as_deref().unwrap_or_default(),
                                            44.,
                                            0.,
                                            cx,
                                        )
                                    },
                                )
                                .when(matches!(id, 5 | 7 | 8 | RANK), |d| {
                                    d.child(div().opacity(0.7).child(format!("{:02}", i + 1)))
                                })
                                .child(
                                    column()
                                        .min_w_0()
                                        .flex_1()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(t.title.clone()),
                                        )
                                        .when(!song_row::artist(&t.artist).is_empty(), |d| {
                                            d.child(
                                                div()
                                                    .truncate()
                                                    .opacity(0.65)
                                                    .text_size(px(12.))
                                                    .child(song_row::artist(&t.artist).to_owned()),
                                            )
                                        }),
                                )
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |p, _, _, cx| {
                                        p.act(Action::Home(Op::Song(id, i)), cx)
                                    }),
                                );
                        group = group.child(HomeTrack {
                            probe: probe.filter(|_| id == LOCAL && i == 0).cloned(),
                            section: id,
                            index: i,
                            line,
                        });
                        continue;
                    } else if !s.loaded {
                        line = line
                            .child(div().size(px(44.)).rounded_lg().bg(rgba(0x9999aa22)))
                            .child(
                                div()
                                    .w(relative(0.46))
                                    .h(px(12.))
                                    .rounded_full()
                                    .bg(rgba(0x9999aa22)),
                            );
                    } else {
                        break;
                    }
                    group = group.child(line);
                }
                body = body.child(group);
            }
        } else {
            for i in start..start + cols {
                if let Some(list) = s.lists.get(i) {
                    let target = list.action;
                    let key = (id, i);
                    let active = self.hovered == Some(key);
                    let [lift, scale, shade] = self.motion.entry(key).or_default();
                    let y = lift.sample(active, 420., [0.43, 1.53, 0.04, 0.96], win);
                    let zoom = scale.sample(active, 600., [0.28, 0.5, 0.08, 1.], win);
                    let alpha = shade.sample(active, 280., [0., 0., 0.58, 1.], win);
                    let shadow = |dy: f32, blur: f32, opacity: f32| BoxShadow {
                        inset: false,
                        color: rgba((255. * opacity) as u32).into(),
                        offset: point(px(0.), px(dy)),
                        blur_radius: px(blur),
                        spread_radius: px(0.),
                    };
                    body = body.child(
                        column()
                            .id(("home-card", id * 100 + i))
                            .on_hover(cx.listener(move |p, hover: &bool, _, cx| {
                                let b = &mut p.shell.as_mut().unwrap().home.browse;
                                if *hover {
                                    b.hovered = Some(key)
                                } else if b.hovered == Some(key) {
                                    b.hovered = None
                                }
                                cx.notify();
                            }))
                            .flex_none()
                            .w(px(card))
                            .gap_2()
                            .cursor_pointer()
                            .child(
                                self.art(&list.cover, card, zoom, cx)
                                    .relative()
                                    .top(px(-5. * y))
                                    .shadow(vec![
                                        shadow(
                                            2. + 14. * alpha,
                                            8. + 26. * alpha,
                                            0.08 + 0.12 * alpha,
                                        ),
                                        shadow(3., 8., 0.1 * alpha),
                                    ]),
                            )
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .max_h(px(40.))
                                    .overflow_hidden()
                                    .child(list.title.clone()),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |p, _, _, cx| p.act(target, cx)),
                            ),
                    );
                } else if !s.loaded {
                    body = body.child(
                        div()
                            .flex_none()
                            .size(px(card))
                            .rounded_xl()
                            .bg(rgba(0x9999aa22)),
                    )
                }
            }
        }
        self.sections.insert(id, s);
        column()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .gap_2()
            .when(boxed, |d| d.rounded_xl().p(px(14.)).bg(rgba(0x9999aa16)))
            .child(head)
            .children(subhead)
            .child(body)
    }
}
impl Shell {
    pub(in crate::shell) fn verify_home_media(&mut self, online: bool) {
        self.state.home_hidden = ["radar", "continue", "trending", "recommended"]
            .map(String::from)
            .to_vec();
        self.state.move_section("bilibili", 1, 0);
        self.state.move_section("library", 1, 0);
        self.state.home_hidden.push("bili_favorites".into());
        let saved: State =
            serde_json::from_slice(&serde_json::to_vec(&self.state).unwrap()).unwrap();
        assert_eq!(saved.feed_order(false), [HOT, RANK, LOCAL, RECENT, LISTS]);
        self.state.home_hidden.pop();
        self.home.browse = Default::default();
        if !online {
            self.state.home_hidden.push("bilibili".into());
            self.explore.library_fixture();
            self.cloud.home_fixture();
            self.library_shelves();
            let shelves = &self.home.browse.sections;
            assert_eq!(shelves[&FOLDERS].len(), 1);
            assert!(matches!(
                shelves[&FOLDERS].lists[0].action,
                Action::BiliFolder(1)
            ));
            assert!(matches!(
                shelves[&LISTS].lists[1].action,
                Action::Load(cloud::Section::Playlist(24))
            ));
            let mut titles: Vec<_> = shelves[&LOCAL]
                .songs
                .iter()
                .map(|t| t.title.as_str())
                .collect();
            titles.sort_unstable();
            let mut expected: Vec<_> = self
                .tracks
                .iter()
                .filter(|t| t.source == neri_model::TrackSource::Local)
                .map(|t| t.title.as_str())
                .collect();
            expected.sort_unstable();
            assert_eq!(expected.len(), 2);
            assert_eq!(titles, expected);
            assert_eq!(shelves[&RECENT].len(), 2);
            println!(
                "PASS media library local={titles:?} recent=2 created=1 collections excluded, NetEase playlist targets"
            );
        }
        println!("PASS Bili and media order, visibility and JSON reload");
    }
    pub(in crate::shell) fn original_loaded(&self) -> bool {
        let b = &self.home.browse;
        b.original && b.sections.get(&RANK).is_some_and(|s| s.loaded)
    }
    pub(in crate::shell) fn verify_rank(&mut self, original: bool) {
        let b = &mut self.home.browse;
        assert_eq!(b.original, original);
        for id in [RANK, HOT] {
            let shelf = &b.sections[&id];
            assert!(
                shelf.len() > 0
                    && shelf
                        .songs
                        .iter()
                        .all(|t| t.source == neri_model::TrackSource::Bilibili)
            );
            if id == RANK {
                assert!(shelf.period > 0)
            }
            println!(
                "PASS online {} original={original} period={} tracks={}",
                BLOCKS[id].0,
                shelf.period,
                shelf.len()
            );
        }
        if original {
            b.rank(false);
            assert!(b.sections[&RANK].loaded);
            b.rank(true);
            println!("PASS both rank tabs cached");
        } else {
            b.probe_rank = true;
        }
    }
    fn library_shelves(&mut self) {
        use neri_model::TrackSource;
        let b = &self.home.browse;
        if !b.initialized || b.library_dirty {
            let mut recent = Shelf::default();
            if self.shown("recent") {
                recent.songs = self
                    .recent_indices()
                    .into_iter()
                    .map(|i| &self.tracks[i])
                    .filter(|t| self.state.international || t.source != TrackSource::Youtube)
                    .take(24)
                    .cloned()
                    .collect();
            }
            let mut local = Shelf::default();
            if self.shown("local_music") {
                local.songs = self
                    .tracks
                    .iter()
                    .filter(|t| t.source == TrackSource::Local)
                    .take(24)
                    .cloned()
                    .collect();
            }
            let b = &mut self.home.browse;
            b.replace_library(RECENT, recent);
            b.replace_library(LOCAL, local);
            b.initialized = true;
            b.library_dirty = false;
        }
        // Login and playlist refresh can finish while the home page is visible.
        for id in [FOLDERS, LISTS] {
            let visible = self.shown(BLOCKS[id].0);
            let rows = self
                .explore
                .home_folders()
                .take(if id == FOLDERS { 12 } else { 0 })
                .chain(
                    self.cloud
                        .home_lists()
                        .take(if id == LISTS { 12 } else { 0 }),
                )
                .take(if visible { 12 } else { 0 });
            let b = &mut self.home.browse;
            let mut lists: Vec<_> = rows
                .map(|(key, name, cover)| List {
                    action: if id == FOLDERS {
                        Action::BiliFolder(key)
                    } else {
                        Action::Load(cloud::Section::Playlist(key))
                    },
                    title: name.into(),
                    cover: cover.into(),
                })
                .collect();
            if self.state.international && visible && id == LISTS {
                lists.extend(
                    self.music
                        .home_cards()
                        .take(12)
                        .map(|(i, title, cover)| List {
                            title: title.into(),
                            cover: cover.into(),
                            action: Action::Music(explore::music::Op::Open(i)),
                        }),
                );
            }
            b.replace_library(
                id,
                Shelf {
                    lists,
                    ..Default::default()
                },
            );
        }
    }
    pub(super) fn load_shelves(&mut self, cx: &mut Context<Player>) {
        let logged = self.cloud.session.is_some();
        if self.home.browse.logged != logged {
            self.home.browse = Browse {
                logged,
                ..Default::default()
            }
        }
        self.library_shelves();
        if self.state.international {
            if !self.home.browse.yt.started && (self.shown("spotlight") || self.shown("feed")) {
                self.load_youtube_home(cx)
            }
            self.home.browse.rebuild(&self.state);
            return;
        }
        if self.smoke && std::env::var_os("NERI_HOME_ONLINE").is_none() {
            return;
        }
        for id in self.state.feed_order(logged) {
            if id < 2 || id == 4 || id >= RECENT {
                continue;
            }
            let b = &mut self.home.browse;
            if b.fetching >= 3 {
                break;
            }
            if b.sections.get(&id).is_some_and(|s| {
                s.fetched
                    .is_none_or(|t| t.elapsed() < Duration::from_secs(600))
            }) {
                continue;
            }
            let original = b.original;
            let bili = matches!(id, RANK | HOT).then(|| {
                self.explore.fetch_home_music(if id == HOT {
                    0
                } else if original {
                    2
                } else {
                    1
                })
            });
            let generation = b.generation.clone();
            b.sections.insert(id, Default::default());
            b.fetching += 1;
            let session = self.cloud.session.clone();
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        if let Some(request) = bili {
                            let (period, songs) = cloud::runtime().ok()?.block_on(request)?;
                            return Some(Shelf {
                                period,
                                songs,
                                loaded: true,
                                fetched: Some(Instant::now()),
                                ..Default::default()
                            });
                        }
                        let api = session.or_else(|| cloud::session().ok())?;
                        let data = cloud::runtime()
                            .ok()?
                            .block_on(api.get_home_section(BLOCKS[id].0, Some(30), false))
                            .ok()?;
                        Some(Shelf::parse(id, data))
                    })
                    .await
                    .unwrap_or_else(|| Shelf {
                        loaded: true,
                        ..Default::default()
                    });
                let _ = this.update(cx, |p, cx| {
                    let b = &mut p.shell.as_mut().unwrap().home.browse;
                    if Arc::ptr_eq(&generation, &b.generation) {
                        if std::env::var_os("NERI_HOME_ONLINE").is_some() {
                            println!("home {}: {}", BLOCKS[id].0, result.len())
                        }
                        if id == RANK && original != b.original {
                            b.alternate = Some(result);
                        } else {
                            b.sections.insert(id, result);
                        }
                        b.fetching -= 1;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }
    pub(super) fn render_shelves(
        &mut self,
        mut feed: Stateful<Div>,
        range: &[usize],
        order: &mut usize,
        width: f32,
        elapsed: f32,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Stateful<Div> {
        let ids: Vec<_> = range
            .iter()
            .copied()
            .filter(|&id| {
                (id >= FEED || self.shown(BLOCKS[id].0))
                    && self.home.browse.sections.contains_key(&id)
            })
            .collect();
        let mut remaining = ids.as_slice();
        while let Some(&first) = remaining.first() {
            let group = |id| match id {
                0..=3 => 0,
                5..=8 => 1,
                RANK | HOT => 2,
                GUESS | DAILY => 4,
                FEED.. => 5,
                _ => 3,
            };
            let n = remaining
                .iter()
                .take_while(|&&id| {
                    (songs(id) || !self.home.browse.sections[&id].songs.is_empty())
                        && group(id) == group(first)
                })
                .count();
            let cols = if width >= 1320. && n == 4 {
                4
            } else if width >= 980. && n == 3 {
                3
            } else if width >= 680. {
                2
            } else {
                1
            };
            // A wrapped song grid enters as one block, regardless of column count.
            let count = n.max(1);
            let mut grid = column().gap(px(20.));
            for chunk in remaining[..count].chunks(cols) {
                let w = (width - 20. * (chunk.len() - 1) as f32) / chunk.len() as f32;
                let mut line = row().gap(px(20.)).items_start();
                for &id in chunk {
                    line = line.child(self.home.browse.section(
                        id,
                        w,
                        n > 1,
                        self.home.row_probe.as_ref(),
                        win,
                        cx,
                    ));
                }
                grid = grid.child(line);
            }
            feed = feed.child(block(elapsed, *order, win).child(grid));
            *order += 1;
            remaining = &remaining[count..];
        }
        feed
    }
}
