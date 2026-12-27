use super::Action::*;
use super::*;
use serde_json::Value;
mod sections;
#[derive(Serialize, Deserialize)]
pub(in crate::shell) struct Follow {
    pub(in crate::shell) key: String,
    pub(in crate::shell) name: String,
    pub(in crate::shell) cover: Option<String>,
    #[serde(default)]
    pub(in crate::shell) added: i64,
}

#[derive(Serialize, Deserialize)]
pub(in crate::shell) struct Snapshot {
    pub(in crate::shell) key: String,
    pub(in crate::shell) name: String,
    pub(in crate::shell) youtube: bool,
    pub(in crate::shell) tracks: Vec<TrackInfo>,
    #[serde(default)]
    pub(in crate::shell) added: i64,
    #[serde(default)]
    pub(in crate::shell) creator: String,
    #[serde(default)]
    pub(in crate::shell) cover: Option<String>,
}
impl Snapshot {
    pub(in crate::shell) fn cloud_section(&self) -> Option<cloud::Section> {
        let (kind, id) = self.key.strip_prefix("netease:")?.split_once(':')?;
        let id = id.parse().ok()?;
        match kind {
            "playlist" => Some(cloud::Section::Playlist(id)),
            "album" => Some(cloud::Section::Album(id)),
            _ => None,
        }
    }
    pub(in crate::shell) fn len(&self) -> usize {
        self.tracks.len()
    }
}
#[derive(Default)]
pub(super) struct Profile {
    pub cover: Option<String>,
    pub subtitle: String,
    expanded: bool,
    tab: usize,
    entries: Vec<(Provider, String, String)>,
    note: String,
    request: u64,
    page: u32,
    more: bool,
    busy: bool,
    sections: Vec<sections::Section>,
    tabs: Vec<chrome::Transition>,
    follow: chrome::Transition,
    from_favorites: bool,
}
#[derive(Clone, Copy)]
pub(in crate::shell) enum Op {
    Save,
    Open(usize),
    Tab(usize),
    Content(usize),
    Expand,
    Retry,
    More,
    Follow,
    Revisit(usize),
    Link(usize),
}

fn collections(body: &Value, mid: u64) -> Vec<(Provider, String, String)> {
    let mut result = vec![];
    for (key, id, series) in [
        ("seasons_list", "season_id", false),
        ("series_list", "series_id", true),
    ] {
        for row in body["data"]["items_lists"][key]
            .as_array()
            .into_iter()
            .flatten()
        {
            let meta = row.get("meta").unwrap_or(row);
            let Some(n) = meta[id].as_u64().filter(|n| *n > 0) else {
                continue;
            };
            let Some(name) = meta["name"]
                .as_str()
                .or_else(|| meta["title"].as_str())
                .filter(|n| !n.is_empty())
            else {
                continue;
            };
            result.push((
                if series {
                    Provider::Series(mid, n)
                } else {
                    Provider::Collection(mid, n)
                },
                name.into(),
                match meta["cover"].as_str().unwrap_or_default() {
                    url if url.starts_with("//") => format!("https:{url}"),
                    url => url.into(),
                },
            ));
        }
    }
    result
}
impl Profile {
    pub(in crate::shell::explore) fn cancel_pending(&mut self) {
        self.busy = false;
        self.request = 0;
    }
    fn append(&mut self, mid: u64, page: u32, body: &Value) {
        self.busy = false;
        let lists = &body["data"]["items_lists"];
        if !lists.is_object() {
            self.note = "合集读取失败".into();
            self.more = true;
            return;
        }
        for item in collections(body, mid) {
            if !self.entries.iter().any(|v| v.0 == item.0) {
                self.entries.push(item)
            }
        }
        self.page = page;
        self.more = u64::from(page) * 20 < lists["page"]["total"].as_u64().unwrap_or_default();
        self.note = "暂无内容".into();
    }
}
impl Explore {
    pub(in crate::shell) fn detail_page(&self) -> bool {
        self.saved.is_some()
            || matches!(
                self.provider,
                Provider::Detail(_)
                    | Provider::Uploader(_)
                    | Provider::Collection(..)
                    | Provider::Series(..)
            )
            || (self.provider == Provider::Folder && !self.rows.is_empty())
    }
    pub(in crate::shell) fn detail_motion(&self) -> u8 {
        if self.saved.is_some() {
            209
        } else if self.artist() {
            if self.provider.youtube() {
                150 + (self.profile.tab % 50) as u8
            } else {
                204 + self.profile.tab as u8
            }
        } else {
            207
        }
    }
    fn artist(&self) -> bool {
        self.saved.is_none()
            && matches!(
                self.provider,
                Provider::Uploader(_) | Provider::Detail(true)
            )
    }
    fn name(&self) -> String {
        if !self.heading.is_empty() {
            return self.heading.clone();
        }
        self.rows
            .first()
            .map(|t| if self.artist() { &t.artist } else { &t.album })
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| {
                if self.artist() {
                    "UP 主".into()
                } else {
                    "收藏歌单".into()
                }
            })
    }
    fn key(&self) -> String {
        self.saved.clone().unwrap_or_else(|| match self.provider {
            Provider::Detail(_) => format!("youtube:{}", self.query),
            Provider::Folder => format!("folder:{}", folder_id(&self.query).unwrap_or_default()),
            Provider::Collection(m, i) => format!("collection:{m}:{i}"),
            Provider::Series(m, i) => format!("series:{m}:{i}"),
            Provider::Uploader(m) => format!("uploader:{m}"),
            _ => String::new(),
        })
    }
    pub(super) fn load_profile(&mut self, mid: u64, cx: &mut Context<Player>) {
        if self.profile.busy {
            return;
        }
        self.profile.busy = true;
        self.profile.more = true;
        let page = self.profile.page + 1;
        let jar = self.cookies();
        let serial = self.serial;
        self.profile.request = serial;
        self.profile.note = "正在读取…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let rt = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .ok()?;
                    rt.block_on(async move {
                        let api = login::api(jar).ok()?;
                        let info = if page == 1 {
                            api.get_uploader_profile(mid).await.unwrap_or_default()
                        } else {
                            Value::Null
                        };
                        let body = api.get_uploader_contents(mid, page).await.ok();
                        Some((info, body))
                    })
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                let e = &mut p.shell.as_mut().unwrap().explore;
                if e.provider != Provider::Uploader(mid) || e.profile.request != serial {
                    return;
                }
                let (info, body) = result.unwrap_or_default();
                let data = &info["data"];
                if let Some(name) = data["name"].as_str() {
                    e.heading = name.into();
                    e.profile.cover = data["face"].as_str().map(String::from);
                    e.profile.subtitle = data["sign"].as_str().unwrap_or_default().into();
                }
                e.profile.append(mid, page, &body.unwrap_or_default());
                cx.notify()
            });
        })
        .detach();
    }
    pub(in crate::shell) fn other_tab(&self) -> bool {
        if self.provider == Provider::Detail(true) {
            self.rows.is_empty() && !self.profile.sections.is_empty()
        } else {
            self.profile.tab != 0
        }
    }
}
impl Shell {
    pub(in crate::shell) fn saved_bar(&self, cx: &mut Context<Player>) -> impl IntoElement {
        let mut bar = row().flex_none();
        if !self.state.followed_creators.is_empty() {
            bar = bar.child("关注的歌手");
            for (i, f) in self.state.followed_creators.iter().enumerate() {
                bar = bar.child(button(f.name.clone(), false, Creator(Op::Revisit(i)), cx))
            }
        }
        if !self.state.saved_playlists.is_empty() {
            bar = bar.child("收藏歌单")
        }
        for (i, l) in self.state.saved_playlists.iter().enumerate() {
            bar = bar.child(button(l.name.clone(), false, Creator(Op::Open(i)), cx))
        }
        row()
            .flex_none()
            .id("saved-playlists")
            .overflow_x_scroll()
            .child(bar)
    }
    pub(in crate::shell) fn creator_header(
        &mut self,
        width: f32,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Div {
        let e = &mut self.explore;
        let mut root = column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_3()
            .px(px((width * 0.026)
                .clamp(18., 36.)
                .max((width - 1480.) / 2.)));
        if self.field.kind.is_some() {
            return root.child(self.tools(cx));
        }
        let back = if e.saved.is_some() || e.profile.from_favorites {
            Go(Page::Favorites)
        } else if e.previous.is_some() {
            ExploreBack
        } else {
            SearchBack
        };
        let name = e.name();
        let platform = if e.provider.youtube() {
            "YouTube Music"
        } else {
            "哔哩哔哩"
        };
        root = root.child(
            row()
                .flex_none()
                .h(px(48.))
                .child(icon_button(42, false, back, cx))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(name.clone()),
                )
                .child(
                    row()
                        .rounded_full()
                        .h(px(34.))
                        .px_3()
                        .bg(rgba(0x9999aa22))
                        .cursor_text()
                        .child(symbol(27, 18.))
                        .child("搜索歌曲")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, _, cx| p.act(Edit(input::Kind::PlaylistFilter), cx)),
                        ),
                ),
        );
        if self.batch.is_some() {
            return root;
        }
        let saved = self.state.saved_playlists.iter().any(|l| l.key == e.key());
        let summary = if let Some(section) = e.profile.sections.get(e.profile.tab)
            && e.rows.is_empty()
        {
            format!(
                "{} · {} 项 · {platform}",
                section.title,
                section.links.len()
            )
        } else {
            format!("{} 首歌曲 · {platform}", e.rows.len())
        };
        let mut actions = row().flex_wrap().gap_2();
        if !e.rows.is_empty() {
            actions = actions
                .child(button("播放全部", true, Play(0), cx))
                .child(button("随机播放", false, PlaylistShuffle, cx))
                .child(button(
                    if saved {
                        "取消收藏"
                    } else {
                        "收藏当前曲目为歌单"
                    },
                    saved,
                    Creator(Op::Save),
                    cx,
                ));
        }
        if e.next.is_some() && !e.other_tab() {
            actions = actions.child(button("加载更多", false, SearchVideo(e.provider, true), cx))
        }
        if e.artist() {
            let key = e.key();
            let followed = self.state.followed_creators.iter().any(|f| f.key == key);
            let t = e
                .profile
                .follow
                .sample(followed, 150., [0.2, 0., 0., 1.], win);
            if !e.heading.is_empty() {
                actions = actions.child(
                    row()
                        .h(px(42.))
                        .px_4()
                        .rounded_full()
                        .border_1()
                        .border_color(rgba(0x9999aa48))
                        .bg(rgba(0x9677ff00 + (t * 68.) as u32))
                        .cursor_pointer()
                        .hover(|v| v.bg(rgba(0x9677ff33)))
                        .child(if followed {
                            "✓  已关注"
                        } else {
                            "＋  关注"
                        })
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, _, cx| p.act(Creator(Op::Follow), cx)),
                        ),
                );
            }
            if e.provider.youtube()
                && let Some(section) = e.profile.sections.get(e.profile.tab)
                && section.more.is_some()
            {
                actions = actions.child(button(
                    if e.profile.busy {
                        "加载中…"
                    } else {
                        "加载更多"
                    },
                    false,
                    Creator(Op::More),
                    cx,
                ))
            }
            let size = if width < 700. { 72. } else { 100. };
            let avatar = if e.profile.cover.is_some() {
                self.cloud.avatar_art(e.profile.cover.as_deref(), size, cx)
            } else {
                div()
                    .size(px(size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgba(0x9999aa29))
                    .child(symbol(36, 44.))
            };
            let mut hero = column()
                .flex_none()
                .p(px(20.))
                .rounded(px(24.))
                .gap(px(20.))
                .bg(rgb(if self.state.light { 0xedecf2 } else { 0x26262c }))
                .child(
                    row()
                        .gap(px(18.))
                        .child(avatar.rounded_full().overflow_hidden())
                        .child(
                            column()
                                .min_w_0()
                                .flex_1()
                                .gap_1()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::BOLD)
                                        .text_size(px(if width < 700. { 22. } else { 28. }))
                                        .child(name),
                                )
                                .child(div().opacity(0.7).text_size(px(13.)).child(summary)),
                        ),
                )
                .child(actions);
            if !e.profile.subtitle.is_empty() {
                hero = hero.child(
                    div()
                        .id("creator-bio")
                        .text_size(px(13.))
                        .opacity(0.76)
                        .cursor_pointer()
                        .when(!e.profile.expanded, |v| v.truncate())
                        .when(e.profile.expanded, |v| {
                            v.max_h(px(108.)).overflow_y_scroll()
                        })
                        .child(e.profile.subtitle.clone())
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, _, cx| p.act(Creator(Op::Expand), cx)),
                        ),
                );
            }
            root = root.child(hero);
            let labels: Vec<String> = if e.provider.youtube() {
                e.profile.sections.iter().map(|s| s.title.clone()).collect()
            } else {
                ["投稿", "合集", "系列"].map(String::from).to_vec()
            };
            if !labels.is_empty() {
                let mut tabs = row()
                    .flex_none()
                    .id("creator-tabs")
                    .overflow_x_scroll()
                    .gap_0()
                    .p(px(4.))
                    .rounded(px(24.))
                    .bg(rgba(0x9999aa18));
                e.profile.tabs.resize_with(labels.len(), Default::default);
                for (i, label) in labels.into_iter().enumerate() {
                    let t =
                        e.profile.tabs[i].sample(e.profile.tab == i, 150., [0.2, 0., 0., 1.], win);
                    tabs = tabs.child(
                        row()
                            .flex_1()
                            .min_w(px(98.))
                            .justify_center()
                            .h(px(42.))
                            .rounded(px(20.))
                            .cursor_pointer()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .bg(rgba(0x9677ff00 + (t * 70.) as u32))
                            .when(e.profile.tab != i, |r| r.hover(|v| v.bg(rgba(0x9999aa20))))
                            .child(div().truncate().child(label))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |p, _, _, cx| p.act(Creator(Op::Tab(i)), cx)),
                            ),
                    )
                }
                root = root.child(tabs);
            }
        } else {
            root = root
                .child(div().opacity(0.72).child(summary))
                .child(actions)
        }
        if !e.message.is_empty() && (!e.other_tab() || e.provider.youtube()) {
            root = root.child(
                row()
                    .child(e.message.clone())
                    .when(e.rows.is_empty() && e.message.contains("失败"), |v| {
                        v.child(button("重试", false, Creator(Op::Retry), cx))
                    }),
            )
        }
        if e.provider == Provider::Detail(true)
            && let Some(section) = e.profile.sections.get(e.profile.tab)
            && !section.links.is_empty()
        {
            let tab = e.profile.tab;
            let list = uniform_list(
                ("creator-links", tab),
                section.links.len(),
                cx.processor(move |p, range: std::ops::Range<usize>, _, cx| {
                    let s = p.shell.as_mut().unwrap();
                    range
                        .filter_map(|i| {
                            let link = s.explore.profile.sections.get(tab)?.links.get(i)?;
                            Some(
                                row()
                                    .map(|r| {
                                        menu::collection(
                                            r,
                                            Creator(Op::Link(i)),
                                            menu::youtube_url(&link.id),
                                            cx,
                                        )
                                    })
                                    .w_full()
                                    .flex_none()
                                    .h(px(68.))
                                    .rounded_lg()
                                    .cursor_pointer()
                                    .hover(|v| v.bg(rgba(0x9999aa20)))
                                    .child(s.cloud.library_cover(&link.cover, cx))
                                    .child(
                                        column()
                                            .flex_1()
                                            .min_w_0()
                                            .child(div().truncate().child(link.title.clone()))
                                            .child(
                                                div()
                                                    .truncate()
                                                    .opacity(0.65)
                                                    .text_sm()
                                                    .child(link.subtitle.clone()),
                                            ),
                                    )
                                    .child(symbol(41, 18.))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |p, _, _, cx| {
                                            p.act(Creator(Op::Link(i)), cx)
                                        }),
                                    ),
                            )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .min_h_0()
            .flex_1();
            root = root.child(list);
        } else if e.other_tab() {
            let mut list = column().id("creator-contents").overflow_y_scroll().flex_1();
            let mut count = 0;
            for (i, (provider, title, url)) in e.profile.entries.iter().enumerate() {
                if matches!(provider, Provider::Series(..)) != (e.profile.tab == 2) {
                    continue;
                }
                count += 1;
                list = list.child(
                    row()
                        .map(|r| {
                            menu::collection(
                                r,
                                Creator(Op::Content(i)),
                                match provider {
                                    Provider::Series(m, id) => format!(
                                        "https://space.bilibili.com/{m}/lists/{id}?type=series"
                                    ),
                                    Provider::Collection(m, id) => format!(
                                        "https://space.bilibili.com/{m}/lists/{id}?type=season"
                                    ),
                                    _ => String::new(),
                                },
                                cx,
                            )
                        })
                        .flex_none()
                        .h(px(68.))
                        .rounded_lg()
                        .cursor_pointer()
                        .hover(|v| v.bg(rgba(0x9999aa20)))
                        .child(self.cloud.library_cover(url, cx))
                        .when(
                            i == 0
                                && self.smoke
                                && self.motion.settled()
                                && std::env::var_os("NERI_MENU_CAPTURE").is_some(),
                            |r| {
                                r.child(
                                    canvas(
                                        |_, _, _| (),
                                        |b: Bounds<Pixels>, _, _, _| {
                                            println!(
                                                "DRAG_READY {} {}",
                                                f32::from(b.origin.x + b.size.width - px(32.)),
                                                f32::from(b.origin.y + px(34.))
                                            );
                                        },
                                    )
                                    .absolute()
                                    .inset_0()
                                    .size_full(),
                                )
                                .on_mouse_move(|_, _, _| println!("DRAG_HOVER"))
                            },
                        )
                        .child(div().flex_1().truncate().child(title.clone()))
                        .child(symbol(41, 18.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| p.act(Creator(Op::Content(i)), cx)),
                        ),
                );
            }
            if count == 0 || e.profile.note.contains("失败") {
                list = list.child(e.profile.note.clone())
            }
            if e.profile.more && !e.profile.busy {
                list = list.child(button(
                    if e.profile.note.contains("失败") {
                        "重试"
                    } else {
                        "加载更多"
                    },
                    false,
                    Creator(Op::More),
                    cx,
                ))
            }
            root = root.child(list);
        }
        root
    }
}
impl Player {
    pub(in crate::shell) fn verify_creator_tabs(&mut self, cx: &mut Context<Self>) {
        let e = &mut self.shell.as_mut().unwrap().explore;
        e.serial += 1;
        e.provider = Provider::Uploader(123);
        e.saved = None;
        e.heading = "音乐现场".into();
        e.rows.clear();
        e.links.clear();
        e.message.clear();
        e.profile = Profile::default();
        e.profile.subtitle = "记录舞台上的每一次相遇。".into();
        e.profile.append(
            123,
            1,
            &serde_json::json!({"data":{"items_lists":{"page":{"total":21},
                "seasons_list":[{"meta":{"season_id":7,"name":"城市音乐会"}}],
                "series_list":[{"meta":{"series_id":7,"name":"小剧场现场"}}]
            }}}),
        );
        assert!(e.profile.more);
        e.profile.append(123, 2, &Value::Null);
        assert!(e.profile.more && e.profile.page == 1);
        e.profile.append(123,2,&serde_json::json!({"data":{"items_lists":{"page":{"total":21},"seasons_list":[{"season_id":7,"name":"城市音乐会"},{"season_id":9,"title":"夏日音乐节"}]}}}));
        assert!(!e.profile.more && e.profile.entries.len() == 3);
        println!("PASS Bili page 2 retry, duplicate removal and end of catalog");
        assert_eq!(e.profile.entries[0].0, Provider::Collection(123, 7));
        assert_eq!(e.profile.entries[1].0, Provider::Series(123, 7));
        let data = serde_json::json!({"data":{"list":{"vlist":[{"bvid":"BVtest","title":"夏日音乐会","author":"音乐现场"}]}}});
        e.accept(e.serial, uploads(&data, 123, 1));
        self.act(Creator(Op::Tab(2)), cx);
        assert!(self.shell.as_ref().unwrap().explore.other_tab());
        self.act(Creator(Op::Tab(0)), cx);
        assert_eq!(self.item(0).unwrap().url, "bilibili:BVtest");
        self.act(Creator(Op::Tab(1)), cx);
        self.verify_follow(cx);
        println!(
            "PASS Bili creator fixture: collection/series ID collision, tabs and retained uploads"
        );
    }
    pub(in crate::shell) fn verify_follow(&mut self, cx: &mut Context<Self>) {
        self.act(Creator(Op::Follow), cx);
        let s = self.shell.as_ref().unwrap();
        let disk: State = serde_json::from_slice(&serde_json::to_vec(&s.state).unwrap()).unwrap();
        assert_eq!(disk.followed_creators[0].key, s.explore.key());
        self.act(Creator(Op::Follow), cx);
        assert!(
            self.shell
                .as_ref()
                .unwrap()
                .state
                .followed_creators
                .is_empty()
        );
        self.act(Creator(Op::Follow), cx);
        println!("PASS creator follow, state roundtrip, unfollow and refollow");
    }
    pub(in crate::shell) fn verify_sections(&mut self, cx: &mut Context<Self>) {
        let e = &self.shell.as_ref().unwrap().explore;
        let first = e.profile.tab;
        let cards = e
            .profile
            .sections
            .iter()
            .position(|s| !s.links.is_empty() && s.tracks.is_empty())
            .unwrap();
        let count = e.profile.sections.len();
        let urls = e.rows.iter().map(|t| t.url.clone()).collect::<Vec<_>>();
        self.act(Creator(Op::Tab(cards)), cx);
        assert!(self.shell.as_ref().unwrap().explore.rows.is_empty());
        self.act(Creator(Op::Tab(first)), cx);
        assert_eq!(
            self.shell
                .as_ref()
                .unwrap()
                .explore
                .rows
                .iter()
                .map(|t| t.url.clone())
                .collect::<Vec<_>>(),
            urls
        );
        println!("PASS YouTube live {count} sections, card isolation and track order");
        if std::env::var_os("NERI_SECTION_CAPTURE").is_some() {
            self.act(Creator(Op::Tab(cards)), cx)
        }
    }
    pub(in crate::shell) fn creator_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let e = &mut s.explore;
        match op {
            Op::Save => {
                let key = e.key();
                if key.is_empty() || e.rows.is_empty() {
                    return;
                }
                if let Some(n) = s.state.saved_playlists.iter().position(|l| l.key == key) {
                    s.state.saved_playlists.remove(n);
                } else {
                    s.state.saved_playlists.push(Snapshot {
                        added: chrono::Utc::now().timestamp_millis(),
                        creator: String::new(),
                        cover: e.profile.cover.clone(),
                        key,
                        name: e.name(),
                        youtube: e.provider.youtube(),
                        tracks: e.rows.clone(),
                    });
                }
                s.save();
            }
            Op::Open(i) => {
                let Some(l) = s.state.saved_playlists.get(i) else {
                    return;
                };
                if let Some(section) = l.cloud_section() {
                    self.act(Load(section), cx);
                    return;
                }
                *e = Explore {
                    serial: e.serial + 1,
                    login: std::mem::take(&mut e.login),
                    provider: if l.youtube {
                        Provider::Detail(false)
                    } else {
                        Provider::Folder
                    },
                    saved: Some(l.key.clone()),
                    heading: l.name.clone(),
                    rows: l.tracks.clone(),
                    ..Default::default()
                };
                s.page = Page::Explore;
                s.field = Default::default();
                s.batch = None;
            }
            Op::Follow if e.artist() && !e.heading.is_empty() => {
                let key = e.key();
                if let Some(i) = s.state.followed_creators.iter().position(|f| f.key == key) {
                    s.state.followed_creators.remove(i);
                } else {
                    s.state.followed_creators.push(Follow {
                        added: chrono::Utc::now().timestamp_millis(),
                        key,
                        name: e.name(),
                        cover: e.profile.cover.clone(),
                    })
                }
                s.save()
            }
            Op::Revisit(i) => {
                let Some(f) = s.state.followed_creators.get(i) else {
                    return;
                };
                if let Some(id) = f
                    .key
                    .strip_prefix("netease:artist:")
                    .and_then(|v| v.parse().ok())
                {
                    self.act(Action::Load(cloud::Section::Artist(id)), cx);
                    return;
                } else if let Some(id) = f.key.strip_prefix("youtube:") {
                    e.search(Provider::Detail(true), id.into(), false, cx)
                } else if let Some(mid) = f
                    .key
                    .strip_prefix("uploader:")
                    .and_then(|id| id.parse().ok())
                {
                    e.search(Provider::Uploader(mid), String::new(), false, cx)
                } else {
                    return;
                }
                e.previous = None;
                e.profile.from_favorites = true;
                e.heading = f.name.clone();
                e.profile.cover = f.cover.clone();
                s.page = Page::Explore;
                s.batch = None;
                s.field = Default::default();
            }
            Op::More if !e.profile.busy => match e.provider {
                Provider::Uploader(mid) if e.profile.more => e.load_profile(mid, cx),
                Provider::Detail(true) => e.load_sections(Some(e.profile.tab), cx),
                _ => return,
            },
            Op::Link(i) => {
                let Some(link) = e
                    .profile
                    .sections
                    .get(e.profile.tab)
                    .and_then(|s| s.links.get(i))
                    .cloned()
                else {
                    return;
                };
                e.search(Provider::Detail(link.artist), link.id, false, cx);
                e.heading = link.title;
                e.profile.cover = Some(link.cover);
                e.profile.subtitle = link.subtitle;
            }
            Op::Tab(tab) => {
                if e.provider.youtube() {
                    e.select_section(tab)
                } else {
                    e.profile.tab = tab
                }
                s.batch = None;
            }
            Op::Follow | Op::More => return,
            Op::Expand => e.profile.expanded = !e.profile.expanded,
            Op::Content(i) => {
                let Some((provider, name, _)) = e.profile.entries.get(i).cloned() else {
                    return;
                };
                e.search(provider, String::new(), false, cx);
                e.heading = name;
            }
            Op::Retry => {
                let (p, q, prev) = (e.provider, e.query.clone(), e.previous.take());
                e.search(p, q, false, cx);
                e.previous = prev;
            }
        }
        self.refresh();
        cx.notify()
    }
}
