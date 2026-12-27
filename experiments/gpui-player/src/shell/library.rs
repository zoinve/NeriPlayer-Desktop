use super::Action::*;
use super::*;
use input::Kind;
mod artists;
mod indexing;
mod playlists;
mod scan;
mod tabs;
pub(super) use tabs::LibraryTab;
pub(super) mod tags;

pub(super) fn total_duration(duration: u64) -> String {
    let mins = duration / 60000;
    if mins >= 60 {
        format!("{} 小时 {} 分钟", mins / 60, mins % 60)
    } else {
        format!("{} 分 {} 秒", mins, duration / 1000 % 60)
    }
}

#[derive(gpui::IntoElement)]
pub(super) struct HeroAction(u8, Action, u32, u32, WeakEntity<Player>);

pub(super) fn hero_action(icon: u8, action: Action, cx: &mut Context<Player>) -> HeroAction {
    let (accent, ink) = appearance::button_colors(cx);
    HeroAction(icon, action, accent, ink, cx.weak_entity())
}

impl gpui::RenderOnce for HeroAction {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self(icon, action, accent, ink, player) = self;
        let state = win.use_keyed_state(("hero-motion", icon as usize), cx, |_, _| {
            (
                false,
                std::cell::RefCell::new(chrome::Transition::default()),
            )
        });
        let (over, motion) = state.read(cx);
        let t = motion
            .borrow_mut()
            .sample(*over, 150., [0.25, 0.1, 0.25, 1.], win);
        let play = icon == 14;
        row()
            .flex_none()
            .h(px(40.))
            .rounded_full()
            .justify_center()
            .cursor_pointer()
            .when_else(
                play,
                |d| {
                    d.pl(px(16.))
                        .pr(px(22.))
                        .gap(px(6.))
                        .bg(rgb(appearance::mix(accent, 0xffffff, 0.08 * t)))
                        .text_color(rgb(ink))
                        .font_weight(FontWeight::SEMIBOLD)
                        .shadow_sm()
                },
                |d| d.w(px(40.)).bg(rgba(0x9999aa00 | (35. + 28. * t) as u32)),
            )
            .child(symbol(icon, if play { 22. } else { 21. }))
            .when(play, |d| d.child("播放全部"))
            .id(("hero-action", icon as usize))
            .on_hover(move |over, win, cx| {
                state.update(cx, |s, _| s.0 = *over);
                win.refresh()
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let _ = player.update(cx, |p, cx| p.act(action, cx));
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Op {
    Forget(usize),
    Delete(usize),
    ClearRecent,
    Sort(u8),
    Reverse,
    Filter(usize),
    Artists(bool),
    ToggleArtistSort,
    ArtistSort(u8),
    OpenArtist(usize),
    PlayArtist(usize),
    Focus(usize, bool),
    All,
    Move(usize),
    ManageLists,
    MarkList(usize),
    MarkAll,
    RemoveMarked,
}
#[derive(Default)]
pub(super) struct Catalog {
    indexing: indexing::Indexing,
    scan: scan::Preview,
    lists: playlists::ListUi,
    pub(super) artists: bool,
    groups: Vec<artists::Artist>,
    artist_sort: u8,
    show_artist_sort: bool,
    category_fade: Option<artists::CategoryFade>,
    hovered: Option<usize>,
    motion: std::collections::HashMap<usize, [chrome::Transition; 2]>,
    focus: Option<(bool, String)>,
    pub(super) pending: Option<Op>,
}
impl Catalog {
    pub(super) fn filter(
        &mut self,
        tracks: &[TrackInfo],
        visible: &mut Vec<usize>,
        state: &State,
        modified: &std::collections::HashMap<String, std::time::SystemTime>,
    ) {
        if !self.artists {
            self.scan.apply(tracks, visible, state);
        }
        if let Some((artist, label)) = &self.focus {
            visible.retain(|&i| {
                if *artist && self.artists {
                    artists::names(&tracks[i].artist)
                        .iter()
                        .any(|name| name.to_lowercase() == label.to_lowercase())
                } else if *artist {
                    &tracks[i].artist == label
                } else {
                    &tracks[i].album == label
                }
            });
        }
        match state.local_sort {
            1 => visible.sort_by_cached_key(|&i| modified.get(&tracks[i].url).copied()),
            2 => visible.sort_by_cached_key(|&i| tracks[i].title.to_lowercase()),
            3 => visible.sort_by_cached_key(|&i| tracks[i].artist.to_lowercase()),
            4 => visible.sort_by_cached_key(|&i| tracks[i].album.to_lowercase()),
            5 => visible.sort_by_key(|&i| tracks[i].duration_ms),
            _ => {}
        }
        if state.local_descending {
            visible.reverse();
        } else if state.local_sort == 1 {
            let unknown = visible.partition_point(|&i| !modified.contains_key(&tracks[i].url));
            visible.rotate_left(unknown);
        }
    }
}

impl Shell {
    pub(super) fn index_playlist_covers(&mut self) {
        self.playlist_covers.clear();
        if self.state.lists.is_empty() {
            return;
        }
        let covers: std::collections::HashMap<_, _> = self
            .tracks
            .iter()
            .filter_map(|t| {
                Some((
                    t.url.as_str(),
                    t.cover_url.as_deref().filter(|url| !url.is_empty())?,
                ))
            })
            .collect();
        for (name, urls) in &self.state.lists {
            if let Some(url) = urls.iter().find_map(|u| covers.get(u.as_str())) {
                self.playlist_covers.insert(name.clone(), (*url).to_owned());
            }
        }
    }
}
pub(super) fn local_art(url: Option<&str>, size: f32) -> Div {
    row()
        .flex_none()
        .size(px(size))
        .rounded(px(if size > 80. { 20. } else { 10. }))
        .overflow_hidden()
        .justify_center()
        .bg(rgba(0x968ac729))
        .child(symbol(5, size * 0.4))
        .when_some(url, |d, u| {
            d.child(
                img(PathBuf::from(u))
                    .rounded(px(if size > 80. { 20. } else { 10. }))
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover),
            )
        })
}
impl Shell {
    pub(super) fn local_matches(&self) -> Option<Vec<usize>> {
        if self.field.kind != Some(Kind::PlaylistFilter) {
            return None;
        }
        let q = self.field.value.trim().to_lowercase();
        if q.is_empty() {
            return None;
        }
        Some(
            self.visible
                .iter()
                .enumerate()
                .filter_map(|(i, &n)| {
                    let t = if self.page == Page::Explore {
                        &self.explore.rows[n]
                    } else {
                        &self.tracks[n]
                    };
                    [&t.title, &t.artist, &t.album]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&q))
                        .then_some(i)
                })
                .collect(),
        )
    }
    pub(super) fn local_header(&mut self, width: f32, cx: &mut Context<Player>) -> Div {
        let artist = self.page == Page::Library;
        let favorite = self.page == Page::Favorites;
        let n = if favorite { None } else { self.selected };
        let mut root = column()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_2()
            .px(px(song_row::detail_inset(width)));
        let filtering = self.field.kind == Some(Kind::PlaylistFilter);
        if self.field.kind.is_some() && !filtering {
            return root.child(self.tools(cx));
        }
        let wrap = artist && width <= 600.;
        let mut bar = row()
            .flex_none()
            .flex_wrap()
            .h(px(if wrap { 88. } else { 48. }))
            .child(icon_button(
                42,
                false,
                if artist {
                    Action::Catalog(Op::All)
                } else {
                    Go(if favorite { Page::Netease } else { Page::Lists })
                },
                cx,
            ));
        if artist && let Some((_, label)) = &self.catalog.focus {
            bar = bar.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label.clone()),
            );
        }
        if !self.visible.is_empty() {
            bar = bar.child(
                row()
                    .when_else(
                        wrap,
                        |d| d.w_full().flex_none(),
                        |d| d.flex_1().max_w(px(if artist { 320. } else { 360. })),
                    )
                    .rounded_full()
                    .px_3()
                    .h(px(36.))
                    .bg(rgba(0x9999aa22))
                    .child(symbol(27, 18.))
                    .gap_2()
                    .when(filtering, |d| {
                        d.child(
                            self.field
                                .view(self.focus.clone(), cx)
                                .bg(gpui::transparent_black())
                                .p_0(),
                        )
                        .child(button("×", false, Cancel, cx))
                    })
                    .when(!filtering, |d| {
                        d.child(div().opacity(0.65).child(if artist {
                            "搜索歌曲或专辑"
                        } else {
                            "搜索歌单内歌曲"
                        }))
                        .cursor_text()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, _, cx| p.act(Edit(Kind::PlaylistFilter), cx)),
                        )
                    }),
            );
        }
        root = root.child(bar);
        if artist {
            let duration = total_duration(
                self.visible
                    .iter()
                    .map(|&i| self.tracks[i].duration_ms)
                    .sum(),
            );
            return root
                .child(
                    div()
                        .text_size(px(13.))
                        .opacity(0.7)
                        .child(format!("{} 首歌曲 · {duration}", self.visible.len())),
                )
                .when(!self.visible.is_empty(), |d| {
                    d.child(
                        row()
                            .flex_none()
                            .gap(px(10.))
                            .mt_2()
                            .mb_3()
                            .child(hero_action(14, Play(0), cx))
                            .child(
                                row()
                                    .gap_1()
                                    .h(px(40.))
                                    .px_4()
                                    .rounded_full()
                                    .bg(rgba(0x9999aa22))
                                    .cursor_pointer()
                                    .hover(|d| d.bg(rgba(0x9999aa38)))
                                    .child(symbol(18, 20.))
                                    .child("随机播放")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|p, _, _, cx| p.act(PlaylistShuffle, cx)),
                                    ),
                            ),
                    )
                });
        }
        let size = (width * 0.2).clamp(156., 232.);
        let first = self
            .visible
            .iter()
            .map(|&i| &self.tracks[i])
            .find(|t| t.cover_url.as_deref().is_some_and(|u| !u.trim().is_empty()));
        let art = if let Some(t) = first.filter(|t| t.source != neri_model::TrackSource::Local) {
            self.cloud.large_art(t.cover_url.as_deref(), size, cx)
        } else {
            local_art(first.and_then(|t| t.cover_url.as_deref()), size)
        };
        let duration = self
            .visible
            .iter()
            .map(|&i| self.tracks[i].duration_ms)
            .sum::<u64>();
        let total = total_duration(duration);
        let text = (width * 0.034).clamp(24., 40.);
        let info = column()
            .when_else(width <= 560., |d| d.items_center().w_full(), |d| d.flex_1())
            .min_w_0()
            .gap(px(6.))
            .child(
                div()
                    .line_height(px(1.15 * text))
                    .max_h(px(2.3 * text))
                    .overflow_hidden()
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(text))
                    .child(
                        n.map(|n| self.state.lists[n].0.clone())
                            .unwrap_or_else(|| Page::Favorites.name().into()),
                    ),
            )
            .child(
                div()
                    .opacity(0.7)
                    .text_size(px(13.))
                    .child(format!("{} 首歌曲 · {total}", self.visible.len())),
            )
            .child(
                row()
                    .flex_wrap()
                    .when(width <= 560., |d| d.justify_center())
                    .when(!self.visible.is_empty() || n.is_some(), |d| d.mt(px(14.)))
                    .gap_2()
                    .when(!self.visible.is_empty(), |v| {
                        v.child(hero_action(14, Play(0), cx))
                            .child(hero_action(18, PlaylistShuffle, cx))
                            .when(self.batch.is_none(), |d| {
                                d.child(hero_action(43, Batch(batch::Op::Begin), cx))
                            })
                    })
                    .when(favorite && !self.visible.is_empty(), |r| {
                        r.child(self.cloud.heart_sync_control(self.state.accent(), cx))
                    })
                    .when_some(n, |r, n| {
                        r.child(menu::playlist(
                            vec![
                                (46, "重命名", Edit(Kind::Rename)),
                                (22, "导出 M3U8", M3u(true)),
                                (23, "删除歌单", super::Action::Catalog(Op::Delete(n))),
                            ],
                            cx,
                        ))
                        .when(
                            self.catalog.pending == Some(Op::Delete(n)),
                            |d| {
                                d.child(button(
                                    "确认删除歌单",
                                    true,
                                    super::Action::Catalog(Op::Delete(n)),
                                    cx,
                                ))
                            },
                        )
                    }),
            );
        root.child(
            (if width <= 560. {
                column().items_center()
            } else {
                row().items_end()
            })
            .flex_none()
            .gap(px((width * 0.03).clamp(20., 36.)))
            .pt_3()
            .pb(px(28.))
            .border_b_1()
            .border_color(rgba(0x9999aa30))
            .child(art.shadow_md())
            .child(info),
        )
    }
    pub(super) fn confirm_button(
        &self,
        op: Op,
        label: &'static str,
        cx: &mut Context<Player>,
    ) -> Div {
        let pending = self.catalog.pending == Some(op);
        button(
            if pending { "再点确认" } else { label },
            pending,
            super::Action::Catalog(op),
            cx,
        )
    }
    pub(super) fn catalog_op(&mut self, op: Op, cx: &mut Context<Player>) {
        let confirmed = self.catalog.pending.take() == Some(op);
        if !confirmed
            && matches!(
                op,
                Op::Delete(_) | Op::Forget(_) | Op::ClearRecent | Op::RemoveMarked
            )
        {
            self.catalog.pending = Some(op);
            return;
        }
        match op {
            Op::ManageLists | Op::MarkList(_) | Op::MarkAll | Op::RemoveMarked => {
                return self.manage_lists(op);
            }
            Op::Artists(enabled) => {
                self.adding = None;
                self.reset_lists();
                self.catalog.artists = enabled;
                self.catalog.show_artist_sort = false;
                self.catalog.focus = None;
                self.catalog.hovered = None;
                self.field = Default::default();
                self.page = Page::Library;
                return;
            }
            Op::OpenArtist(index) => {
                if let Some(group) = self.catalog.groups.get(index) {
                    self.catalog.focus = Some((true, group.name.clone()));
                    self.catalog.show_artist_sort = false;
                    self.field = Default::default();
                }
                return;
            }
            Op::ToggleArtistSort => {
                self.catalog.show_artist_sort = !self.catalog.show_artist_sort;
                return;
            }
            Op::ArtistSort(mode) => {
                self.catalog.artist_sort = mode;
                self.catalog.show_artist_sort = false;
                return;
            }
            Op::Forget(i) if !self.loading && i < self.state.roots.len() => {
                return self.forget_folder(i, cx);
            }
            Op::Delete(i) if self.selected == Some(i) && i < self.state.lists.len() => {
                self.state.lists.remove(i);
                self.selected = None;
            }
            Op::ClearRecent => {
                self.state.recent.clear();
                self.state.played_at.clear();
            }
            Op::Sort(n) => self.state.local_sort = n,
            Op::Reverse => self.state.local_descending = !self.state.local_descending,
            Op::Filter(i) => {
                self.catalog.scan.toggle(i);
                return;
            }
            Op::Focus(i, artist) => {
                if let Some(t) = self.tracks.get(i) {
                    self.catalog.focus = Some((
                        artist,
                        if artist {
                            t.artist.clone()
                        } else {
                            t.album.clone()
                        },
                    ));
                    self.page = Page::Library;
                    self.field = Default::default();
                }
                return;
            }
            Op::All => {
                self.catalog.focus = None;
                self.field = Default::default();
                return;
            }
            Op::Move(i) if i > 0 && i < self.visible.len() => {
                let Some(n) = self.selected else { return };
                let list = &mut self.state.lists[n].1;
                let find = |row: usize| {
                    list.iter()
                        .position(|u| *u == self.tracks[self.visible[row]].url)
                };
                if let (Some(a), Some(b)) = (find(i), find(i - 1)) {
                    list.swap(a, b);
                }
            }
            _ => return,
        }
        self.save();
    }
    pub(super) fn apply(&self, a: &mut Audio) {
        a.managed = true;
        a.engine.set_speed(self.state.speed as f32 / 100.);
        self.state.sound.apply(a);
        self.apply_karaoke(a);
        self.apply_dsp(a);
    }
    fn insert(&mut self, n: usize) {
        if let Some(urls) = self.adding.take() {
            let list = &mut self.state.lists[n].1;
            let mut seen: HashSet<_> = list.iter().cloned().collect();
            list.extend(urls.into_iter().filter(|url| seen.insert(url.clone())));
        }
        self.selected = Some(n);
    }
    pub(super) fn tools(&self, cx: &mut Context<Player>) -> Div {
        let mut view = column().gap_2();
        if matches!(self.page, Page::Library | Page::Lists) {
            view = view.child(self.local_categories(cx));
            if self.page == Page::Library && !self.catalog.artists {
                view = view.child(self.scan_heading(cx));
                if self.has_chips() {
                    view = view.child(self.scan_folders(cx));
                }
                if !self.loading && self.skipped_files.0 > 0 {
                    view = view.child(self.scan_skipped(cx));
                }
                if self.catalog.scan.total == 0 {
                    return view;
                }
                view = view.child(self.scan_controls(cx));
            }
        }
        if self.page == Page::Lists
            && self.selected.is_none()
            && self.field.kind == Some(Kind::PlaylistFilter)
        {
            return view;
        }
        if self.page == Page::Library && matches!(self.field.kind, None | Some(Kind::Local)) {
            if self.catalog.grid() {
                return view;
            }
        } else if let Some(kind) = self.field.kind {
            let label = match kind {
                Kind::Settings => return view,
                Kind::Local => "搜索本地",
                Kind::Cloud => "搜索网易云",
                Kind::PlaylistFilter => "搜索歌单内歌曲",
                Kind::RecentFilter => "搜索歌曲",
                Kind::Explore => "平台搜索",
                Kind::Address => "服务器地址（含协议）",
                Kind::Username => "用户名",
                Kind::Password => "密码 · 验证并保存",
                Kind::Remote(true) => "GitHub · 所有者/仓库",
                Kind::Remote(false) => "WebDAV · 备份目录 HTTPS 地址",
                Kind::DavUser => "WebDAV · 用户名",
                Kind::SyncTarget(true) => "双向同步 · GitHub 所有者/仓库",
                Kind::Route(true) => "代理 · http://主机:端口 或 socks5://主机:端口",
                Kind::Route(false) => "自定义 DNS over HTTPS · https://主机/dns-query",
                Kind::SyncTarget(false) => "双向同步 · WebDAV 目录 HTTPS 地址",
                Kind::SyncUser => "双向同步 · WebDAV 用户名",
                Kind::SyncSecret(true) => "GitHub · 仓库读写令牌",
                Kind::SyncSecret(false) => "WebDAV · 密码",
                Kind::RemoteSecret(true) => "GitHub · 只读令牌",
                Kind::RemoteSecret(false) => "WebDAV · 密码",
                Kind::ServerSearch => "服务器歌曲搜索",
                Kind::Room(i) => ["一起听服务器", "昵称", "房间号或邀请链接"][i],
                Kind::ModLogin(i) => {
                    return view.child(
                        row()
                            .child(self.mods.login_label(i))
                            .child(self.field.view(self.focus.clone(), cx))
                            .child(button("确定", true, Submit, cx)),
                    );
                }
                Kind::Lyrics => "歌词关键词",
                Kind::DownloadName => {
                    "文件名 · %artist% %title% %album% %source% %id% %audioId% %subAudioId% %hash%"
                }
                Kind::Create => "新歌单名称",
                Kind::Rename => "更改名称",
                Kind::OnlineList(None) => "新建网易云歌单",
                Kind::OnlineList(Some(_)) => "修改网易云歌单名",
            };
            return view.child(
                row()
                    .child(label)
                    .child(self.field.view(self.focus.clone(), cx))
                    .when(kind != Kind::Local, |d| {
                        d.child(button("确定", true, Submit, cx))
                    })
                    .child(button("关闭", false, Cancel, cx)),
            );
        }
        if self.page == Page::Lists {
            if let Some(i) = self.selected {
                view = view.child(
                    row()
                        .id("list-actions")
                        .overflow_x_scroll()
                        .child(button("‹ 歌单", false, Go(Page::Lists), cx))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .child(self.state.lists[i].0.clone()),
                        )
                        .child(button("导出 M3U8", false, M3u(true), cx))
                        .child(button("重命名", false, Edit(Kind::Rename), cx))
                        .child(self.confirm_button(Op::Delete(i), "删除歌单", cx)),
                );
            } else if self.adding.is_some() {
                view = view.child(
                    row()
                        .child("选择要加入的歌单")
                        .child(button("取消", false, Cancel, cx)),
                );
            }
        } else if matches!(
            self.page,
            Page::Library | Page::Home | Page::Favorites | Page::Recent
        ) {
            view = view.child(
                row()
                    .when(self.page != Page::Library, |d| {
                        d.child(button(
                            "搜索歌曲、歌手或专辑 · Ctrl F",
                            false,
                            Edit(Kind::Local),
                            cx,
                        ))
                    })
                    .when(self.page == Page::Home, |d| {
                        d.child("继续收听 · 最近播放与本地精选")
                    })
                    .when(
                        self.page == Page::Recent && !self.state.recent.is_empty(),
                        |d| d.child(self.confirm_button(Op::ClearRecent, "清空本地记录", cx)),
                    )
                    .when(self.page == Page::Library, |d| {
                        d.gap_2()
                            .child(select::trigger(
                                ["默认顺序", "修改时间", "标题", "歌手", "专辑", "时长"],
                                self.state.local_sort.min(5) as usize,
                                |i| super::Action::Catalog(Op::Sort(i as u8)),
                                cx,
                            ))
                            .child(button(
                                if self.state.local_descending {
                                    "↓"
                                } else {
                                    "↑"
                                },
                                false,
                                super::Action::Catalog(Op::Reverse),
                                cx,
                            ))
                    }),
            );
            if self.page == Page::Library && !self.catalog.artists && self.catalog.scan.total > 0 {
                view = view.child(self.scan_summary());
            }
            if self.page == Page::Library
                && let Some((artist, label)) = &self.catalog.focus
            {
                view = view.child(
                    row()
                        .child(button(
                            "全部歌曲",
                            false,
                            super::Action::Catalog(Op::All),
                            cx,
                        ))
                        .child(if *artist { "歌手" } else { "专辑" })
                        .child(div().truncate().child(label.clone())),
                );
            }
        }
        view
    }
    pub(super) fn row_tools(&self, i: usize, cx: &mut Context<Player>) -> Div {
        match self.page {
            Page::Queue => row()
                .when(i > 0, |d| d.child(button("上移", false, Up(i), cx)))
                .child(button("移除", false, Remove(i), cx)),
            Page::Lists | Page::Recent => row()
                .when(self.page == Page::Lists && i > 0, |d| {
                    d.child(icon_button(
                        25,
                        false,
                        super::Action::Catalog(Op::Move(i)),
                        cx,
                    ))
                })
                .child(button("移除", false, Remove(i), cx)),
            _ => row()
                .child(icon_button(22, false, Enqueue(i), cx))
                .child(icon_button(21, false, Add(Some(i)), cx)),
        }
    }
    pub(super) fn effects(&self, cx: &mut Context<Player>) -> Div {
        column()
            .gap_3()
            .child(
                row()
                    .child("播放速度")
                    .child(button("−", false, Speed(-5), cx))
                    .child(format!("{:.2}×", self.state.speed as f32 / 100.))
                    .child(button("+", false, Speed(5), cx)),
            )
            .child(
                row()
                    .child("定时暂停")
                    .children([15, 30, 60, 0].into_iter().map(|m| {
                        button(
                            if m == 0 {
                                "取消".into()
                            } else {
                                format!("{m} 分钟")
                            },
                            false,
                            Timer(m),
                            cx,
                        )
                    }))
                    .when_some(self.sleep, |d, t| {
                        d.child(format!(
                            "剩余 {} 分钟",
                            t.saturating_duration_since(std::time::Instant::now())
                                .as_secs()
                                .div_ceil(60)
                        ))
                    }),
            )
            .child("均衡器 · dB")
            .child(
                row().children(
                    ["60 Hz", "230 Hz", "910 Hz", "3.6 kHz", "14 kHz"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, hz)| {
                            column().items_center().child(hz).child(
                                row()
                                    .gap_1()
                                    .child(button("−", false, Band(i, -100), cx))
                                    .child(format!("{:+}", self.state.bands[i] / 100))
                                    .child(button("+", false, Band(i, 100), cx)),
                            )
                        }),
                ),
            )
    }
}
impl Player {
    pub(crate) fn expanded_controls(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        center: f32,
        base: f32,
        spacing: f32,
        cx: &mut Context<Self>,
    ) {
        let dx = (x - center) / crate::controls::spread(width);
        let dy = y - base;
        let action = if (y - 87.).abs() < 24. && (x - width + 47.).abs() < 24. {
            More
        } else if (dy - 198. * spacing).abs() < 24. && (dx.abs() - 123.).abs() < 24. {
            if dx < 0. { CycleShuffle } else { Repeat }
        } else if (dy - 261. * spacing).abs() < 24.
            && dx.abs() < 144.
            && self.shell.as_ref().unwrap().state.player_ui.dock
        {
            match ((dx + 144.) / 48.) as usize {
                0 => CurrentLike,
                1 => ToggleQueue,
                2 => Preferences(settings::Tab::Playback),
                4 => Preferences(settings::Tab::Audio),
                3 => Mute,
                _ => Add(None),
            }
        } else {
            return;
        };
        self.act(action, cx);
    }
    pub(super) fn library_action(&mut self, action: Action, cx: &mut Context<Self>) {
        let url = match action {
            Add(Some(i)) | Remove(i) => self.item(i).map(|t| t.url.clone()),
            _ => self
                .audio
                .as_ref()
                .and_then(|a| a.queue.current())
                .map(|t| t.url.clone()),
        };
        let s = self.shell.as_mut().unwrap();
        match action {
            Edit(kind) => {
                if kind == Kind::Create
                    && let Some(m) = &mut s.picker
                {
                    m.field = if m.field.kind.is_some() {
                        Default::default()
                    } else {
                        input::Field::new(kind, String::new())
                    };
                    return;
                }
                let value = match kind {
                    Kind::Room(i) => s.room.fields[i].clone(),
                    Kind::Rename => s.state.lists[s.selected.unwrap()].0.clone(),
                    Kind::Cloud => s.cloud.query.clone(),
                    Kind::OnlineList(Some(id)) => s.cloud.list_name(id),
                    Kind::Explore => s.explore.query.clone(),
                    Kind::DownloadName => s.state.prefs.template.clone(),
                    Kind::Lyrics => self
                        .audio
                        .as_ref()
                        .and_then(|a| a.queue.current())
                        .map(|t| format!("{} {}", t.title, t.artist))
                        .unwrap_or_default(),
                    Kind::Route(true) => s.state.system.proxy.clone(),
                    Kind::Route(false) => s.state.system.doh.clone(),
                    Kind::Local => {
                        s.page = Page::Library;
                        String::new()
                    }
                    _ => String::new(),
                };
                s.expanded = false;
                if matches!(kind, Kind::OnlineList(_)) {
                    s.cloud.saved_filter = (s.field.kind == Some(Kind::PlaylistFilter))
                        .then(|| std::mem::take(&mut s.field));
                }
                s.field = input::Field::new(kind, value);
            }
            Submit => {
                if s.picker.is_some() {
                    if s.picker_current(self.audio.as_ref()) {
                        s.create_and_pick(cx);
                    }
                    return;
                }
                if let Some(Kind::Route(proxy)) = s.field.kind {
                    let value = s.field.value.trim().to_owned();
                    if !value.is_empty() && s.change_endpoint(proxy, &value) {
                        s.field = Default::default();
                    } else {
                        s.status = "请检查代理协议与端口，或输入有效的 HTTPS 解析地址".into();
                    }
                    cx.notify();
                    return;
                }
                if let Some(kind @ (Kind::SyncTarget(_) | Kind::SyncUser | Kind::SyncSecret(_))) =
                    s.field.kind
                {
                    let value = std::mem::take(&mut s.field.value);
                    s.field = Default::default();
                    return self.sync_input(kind, value, cx);
                }
                if let Some(Kind::ModLogin(i)) = s.field.kind {
                    let value = std::mem::take(&mut s.field.value);
                    s.field = Default::default();
                    return self.mod_login(i, value, cx);
                }
                if let Some(Kind::RemoteSecret(github)) = s.field.kind {
                    let secret = std::mem::take(&mut s.field.value);
                    s.field = Default::default();
                    return s.import.remote(github, secret, cx);
                }
                if s.field.kind == Some(Kind::Password) {
                    let password = std::mem::take(&mut s.field.value);
                    s.field = Default::default();
                    return s.server.connect(password, cx);
                }
                let name = s.field.value.trim().to_string();
                match s.field.kind {
                    Some(Kind::Settings) => {
                        if let Some((tab, _)) = settings::results(&name).next() {
                            return self.act(Preferences(tab), cx);
                        }
                    }
                    Some(Kind::Room(i)) => {
                        if i < 2 {
                            if (i == 0 && together::endpoint(&name).is_none())
                                || (i == 1 && !(1..=32).contains(&name.chars().count()))
                            {
                                s.status = "请使用无凭据的 HTTPS 地址和 1–32 字昵称".into();
                                cx.notify();
                                return;
                            }
                            let mut prefs = [s.room.fields[0].clone(), s.room.fields[1].clone()];
                            prefs[i] = name.clone();
                            s.state.system.room = Some(prefs);
                            s.save();
                        }
                        s.room.fields[i] = name;
                        s.field = Default::default();
                    }
                    Some(Kind::Remote(github)) => {
                        s.import.target = name;
                        return self.act(
                            Edit(if github {
                                Kind::RemoteSecret(true)
                            } else {
                                Kind::DavUser
                            }),
                            cx,
                        );
                    }
                    Some(Kind::DavUser) => {
                        s.import.user = name;
                        return self.act(Edit(Kind::RemoteSecret(false)), cx);
                    }
                    Some(Kind::DownloadName) => {
                        s.state.prefs.template = if name.is_empty() {
                            "%artist% - %title%".into()
                        } else {
                            name.chars().take(200).collect()
                        };
                        s.field = Default::default();
                        s.save();
                    }
                    Some(Kind::Lyrics) => {
                        if name.is_empty() {
                            return;
                        }
                        s.field = Default::default();
                        return self.search_lyrics(name, cx);
                    }
                    Some(Kind::Address) => {
                        s.server.address = name;
                        return self.act(Edit(Kind::Username), cx);
                    }
                    Some(Kind::Username) => {
                        s.server.username = name;
                        return self.act(Edit(Kind::Password), cx);
                    }
                    Some(Kind::ServerSearch) => {
                        s.field = Default::default();
                        s.server.search(name, cx);
                    }
                    Some(Kind::OnlineList(id)) => {
                        if !cloud::Cloud::valid_list_name(&name) {
                            return;
                        }
                        s.field = s.cloud.saved_filter.take().unwrap_or_default();
                        s.cloud.manage(cloud::Change::Name(id), name, cx);
                    }
                    Some(Kind::Cloud) => return self.act(Load(cloud::Section::Search), cx),
                    Some(Kind::Explore) => {
                        let provider = match s.explore.provider {
                            explore::Provider::Detail(_) => explore::Provider::Youtube,
                            explore::Provider::Uploader(_)
                            | explore::Provider::Hot
                            | explore::Provider::Collection(..)
                            | explore::Provider::Later => explore::Provider::Music,
                            p => p,
                        };
                        return self.act(SearchVideo(provider, false), cx);
                    }
                    Some(Kind::Create | Kind::Rename) => {
                        if name.is_empty() || s.state.lists.iter().any(|l| l.0 == name) {
                            s.status = "请输入未使用的歌单名称".into();
                            return;
                        }
                        if s.field.kind == Some(Kind::Create) {
                            s.state.lists.push((name, vec![]));
                            s.insert(s.state.lists.len() - 1);
                        } else if let Some(n) = s.selected {
                            s.state.replica.rename(&s.state.lists[n].0, &name);
                            s.state.lists[n].0 = name;
                        }
                        s.status.clear();
                        s.field = Default::default();
                        s.save();
                    }
                    _ => {}
                }
            }
            Cancel => {
                s.field = if matches!(s.field.kind, Some(Kind::OnlineList(_))) {
                    s.cloud.saved_filter.take().unwrap_or_default()
                } else {
                    Default::default()
                };
                s.adding = None;
                s.status.clear();
            }
            Select(n) => {
                if n >= s.state.lists.len() {
                    return;
                }
                s.reset_lists();
                s.field = Default::default();
                if s.page != Page::Lists {
                    s.page = Page::Lists;
                    s.comments.close();
                    s.field = Default::default();
                }
                s.insert(n);
                s.save();
            }
            Add(index) => {
                if let Some(url) = url {
                    s.show_picker(s.state.heart_id(&url), vec![url], index.is_none());
                }
            }
            CurrentLike => {
                if let Some(url) = url {
                    s.toggle_heart(url);
                }
            }
            Remove(i) | Up(i) if s.page == Page::Queue => {
                let Some(a) = self.audio.as_mut() else { return };
                let Some(current) = a.queue.current_index else {
                    return;
                };
                if i >= a.queue.tracks.len() {
                    return;
                }
                if s.resolving {
                    s.cancel_open();
                }
                if matches!(action, Up(_)) {
                    a.queue.move_track(i, i.saturating_sub(1));
                } else if current == i {
                    let mut tracks = a.queue.tracks.clone();
                    tracks.remove(i);
                    if tracks.is_empty() {
                        s.finish_listen(false);
                        s.flush_meter(true, false);
                        s.cancel_open();
                        self.audio = None;
                        s.resume.clear();
                    } else {
                        let paused = !a.engine.is_playing;
                        let n = current.min(tracks.len() - 1);
                        self.play_set(tracks, n, paused, cx);
                    }
                    self.refresh();
                    return;
                } else {
                    a.queue.remove_inactive(i);
                }
                s.resume.changed();
            }
            Remove(_) => {
                if let Some(url) = url {
                    if s.page == Page::Recent {
                        s.state.recent.retain(|u| *u != url);
                        s.state.played_at.remove(&url);
                    } else if let Some(n) = s.selected {
                        s.state.lists[n].1.retain(|u| *u != url);
                    }
                    s.save();
                }
            }
            Enqueue(i) => {
                let t = if s.page == Page::Explore {
                    s.explore.rows[i].clone()
                } else if s.page == Page::Server {
                    s.server.rows[i].clone()
                } else {
                    s.tracks[s.visible[i]].clone()
                };
                if let Some(a) = &mut self.audio {
                    if s.resolving {
                        s.cancel_open();
                    }
                    a.queue.enqueue_group(vec![t], false);
                    s.resume.changed();
                    s.status = "已加入播放队列".into();
                } else {
                    self.play_set(vec![t], 0, false, cx);
                    return;
                }
            }
            Timer(m) => {
                s.sleep = (m > 0).then(|| std::time::Instant::now() + Duration::from_secs(m * 60));
            }
            Mute => {
                let delta = if s.state.volume == 0 {
                    s.unmute as i16
                } else {
                    s.unmute = s.state.volume;
                    -(s.unmute as i16)
                };
                return self.act(Volume(delta), cx);
            }
            Dynamic | Speed(_) | Band(..) => {
                match action {
                    Speed(d) => s.state.speed = (s.state.speed as i16 + d).clamp(50, 200) as u16,
                    Band(i, d) => s.state.bands[i] = (s.state.bands[i] + d).clamp(-1200, 1200),
                    _ => {
                        s.state.dynamic = !s.state.dynamic;
                        if s.state.dynamic {
                            s.state.prefs.cover_blur = false;
                        }
                    }
                }
                if let Some(a) = &mut self.audio {
                    s.apply(a);
                }
                s.save();
            }
            _ => {}
        }
        self.refresh()
    }
    pub(super) fn verify_library(&mut self, cx: &mut Context<Self>) {
        use super::Action::Catalog as Run;
        let first = self.item(0).unwrap().url.clone();
        self.act(Run(Op::Reverse), cx);
        assert_ne!(self.item(0).unwrap().url, first);
        self.act(Run(Op::Reverse), cx);
        let i = self.shell.as_ref().unwrap().visible[0];
        self.act(Run(Op::Focus(i, true)), cx);
        assert_eq!(self.item(0).unwrap().url, first);
        self.act(Run(Op::All), cx);
        self.act(Edit(Kind::Local), cx);
        self.shell.as_mut().unwrap().field.value = "不匹配的曲目".into();
        self.refresh();
        assert!(self.shell.as_ref().unwrap().visible.is_empty());
        self.act(Cancel, cx);
        self.act(Add(Some(0)), cx);
        self.act(Edit(Kind::Create), cx);
        self.shell
            .as_mut()
            .unwrap()
            .picker
            .as_mut()
            .unwrap()
            .field
            .value = "实机测试".into();
        self.act(Submit, cx);
        assert_eq!(self.shell.as_ref().unwrap().state.lists[0].1, vec![first]);
        self.shell.as_mut().unwrap().picker = None;
        self.act(Select(0), cx);
        assert_eq!(self.shell.as_ref().unwrap().visible.len(), 1);
        let state: State = serde_json::from_slice(
            &serde_json::to_vec(&self.shell.as_ref().unwrap().state).unwrap(),
        )
        .unwrap();
        assert_eq!(state.lists[0].0, "实机测试");
        self.act(Remove(0), cx);
        assert!(self.shell.as_ref().unwrap().visible.is_empty());
        self.act(Run(Op::Delete(0)), cx);
        assert_eq!(self.shell.as_ref().unwrap().state.lists.len(), 1);
        self.act(Run(Op::Delete(0)), cx);
        assert!(self.shell.as_ref().unwrap().state.lists.is_empty());
        println!("PASS local sort direction, artist focus and two-step playlist deletion");
        self.act(Go(Page::Library), cx);
    }
    pub(super) fn verify_queue(&mut self, cx: &mut Context<Self>) {
        self.act(Up(1), cx);
        self.act(Remove(1), cx);
        self.act(Speed(5), cx);
        self.act(Band(2, 100), cx);
        self.act(Mute, cx);
        self.act(Mute, cx);
        let a = self.audio.as_ref().unwrap();
        assert_eq!(a.queue.current_index, Some(0));
        assert_eq!(a.engine.speed, 1.05);
        assert_eq!(self.shell.as_ref().unwrap().state.volume, 10);
        println!(
            "PASS local search, playlist roundtrip, queue move/remove, speed=1.05 mute/restore"
        );
    }
}
