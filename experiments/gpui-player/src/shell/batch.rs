use super::*;
use neri_model::TrackSource;

#[derive(Clone, Copy)]
pub(super) enum Op {
    Begin,
    Cancel,
    Toggle(usize),
    All,
    Invert,
    Play,
    Next,
    Append,
    Playlist,
    Favorite,
    Remove,
    Download,
}

pub(super) struct Selection {
    pub page: Page,
    pub urls: HashSet<String>,
    confirm: bool,
}

pub(super) fn indicator(checked: bool, accent: u32) -> Div {
    row()
        .w(px(28.))
        .flex_none()
        .justify_center()
        .when_else(checked, |v| v.text_color(rgb(accent)), |v| v.opacity(0.55))
        .child(symbol(if checked { 74 } else { 75 }, 21.))
}

pub(super) struct Hint(pub(super) &'static str);
impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(0x35343a))
            .text_color(white())
            .text_size(px(12.))
            .child(self.0)
    }
}

impl Shell {
    fn filtered_selection(&self) -> Option<Vec<String>> {
        if self.field.kind != Some(input::Kind::PlaylistFilter)
            || self.field.value.trim().is_empty()
        {
            return None;
        }
        if matches!(self.page, Page::Netease | Page::Stats) {
            return Some(
                self.cloud
                    .filtered(&self.field.value)
                    .into_iter()
                    .filter_map(|i| self.cloud.song_key(i))
                    .collect(),
            );
        }
        if !matches!(self.page, Page::Lists | Page::Favorites | Page::Explore) {
            return None;
        }
        let tracks = if self.page == Page::Explore {
            &self.explore.rows
        } else {
            &self.tracks
        };
        Some(
            self.local_matches()?
                .into_iter()
                .map(|i| tracks[self.visible[i]].url.clone())
                .collect(),
        )
    }
    pub(super) fn batch_toolbar(&self, count: usize, cx: &mut Context<Player>) -> Div {
        let Some(b) = &self.batch else {
            if self.page == Page::Library {
                return row()
                    .gap_2()
                    .child(library::hero_action(14, Action::Play(0), cx))
                    .child(library::hero_action(18, Action::PlaylistShuffle, cx))
                    .child(button("多选", false, Action::Batch(Op::Begin), cx));
            }
            return row()
                .child(button(
                    "播放全部",
                    true,
                    if matches!(self.page, Page::Netease | Page::Stats) {
                        Action::PlayCloud(0)
                    } else {
                        Action::Play(0)
                    },
                    cx,
                ))
                .when(self.page != Page::Downloads, |d| {
                    d.child(format!("{count} 首歌曲"))
                })
                .when(self.page != Page::Queue && self.adding.is_none(), |r| {
                    r.child(button("多选", false, Action::Batch(Op::Begin), cx))
                });
        };
        let all = self
            .filtered_selection()
            .map_or(b.urls.len() == count, |urls| {
                !urls.is_empty() && urls.iter().all(|url| b.urls.contains(url))
            });
        let tool = |op: Op, icon: u8, label: &'static str| {
            let enabled = !b.urls.is_empty() || matches!(op, Op::All | Op::Invert | Op::Cancel);
            row()
                .size(px(34.))
                .flex_none()
                .rounded_full()
                .justify_center()
                .when(matches!(op, Op::Remove), |d| d.text_color(rgb(0xf45368)))
                .child(symbol(icon, 19.))
                .id(("selection-action", icon as usize))
                .tooltip(move |_, cx| cx.new(|_| Hint(label)).into())
                .when_else(
                    enabled,
                    |d| {
                        d.cursor_pointer()
                            .hover(|d| d.bg(rgba(0x9999aa30)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |p, _, _, cx| p.act(Action::Batch(op), cx)),
                            )
                    },
                    |d| d.opacity(0.4),
                )
        };
        let tools = row()
            .gap_1()
            .flex_wrap()
            .justify_end()
            .min_w_0()
            .child(tool(
                Op::All,
                if all { 72 } else { 71 },
                if all { "取消全选" } else { "全选" },
            ))
            .child(tool(Op::Invert, 73, "反选"))
            .child(tool(Op::Play, 14, "播放所选歌曲"))
            .child(tool(Op::Next, 44, "下一首播放"))
            .child(tool(Op::Append, 22, "加入队列"))
            .child(tool(Op::Playlist, 21, "加入歌单"))
            .when(self.page != Page::Favorites, |d| {
                d.child(tool(Op::Favorite, 7, "本地喜欢"))
            })
            .when(self.page == Page::Server, |d| {
                d.child(tool(Op::Download, 4, "下载"))
            })
            .when(
                matches!(self.page, Page::Lists | Page::Recent | Page::Favorites),
                |d| {
                    if b.confirm {
                        d.child(button("确认移除", true, Action::Batch(Op::Remove), cx))
                    } else {
                        d.child(tool(Op::Remove, 26, "移除所选歌曲"))
                    }
                },
            )
            .child(tool(Op::Cancel, 76, "退出多选"));
        row()
            .relative()
            .flex_none()
            .px_3()
            .py_2()
            .mb_3()
            .rounded(px(14.))
            .border_1()
            .border_color(rgba(0x9999aa40))
            .shadow_sm()
            .child(crate::backdrop(
                self.state.card() << 8 | 0xb3,
                14.,
                24.,
                1.5,
            ))
            .child(
                div()
                    .flex_none()
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(self.state.accent()))
                    .child(format!("已选 {} 首", b.urls.len())),
            )
            .child(div().flex_1())
            .child(tools)
    }
}

impl Player {
    pub(super) fn verify_batch(&mut self, cx: &mut Context<Self>) {
        let old = self.audio.as_ref().unwrap().queue.clone();
        self.act(Action::Go(Page::Library), cx);
        let first = self.item(0).unwrap().url.clone();
        let second = self.item(1).unwrap().url.clone();
        self.audio.as_mut().unwrap().queue.toggle_shuffle();
        for op in [Op::Begin, Op::Toggle(1), Op::Toggle(0), Op::Next] {
            self.act(Action::Batch(op), cx);
        }
        let q = &mut self.audio.as_mut().unwrap().queue;
        assert!(q.shuffle);
        assert_eq!(q.tracks.len(), 3);
        q.move_track(2, 0);
        let order = q.shuffle_sequence().to_vec();
        q.restore_shuffle_sequence(&[0, 0, 1]);
        assert_eq!(q.shuffle_sequence(), order);
        let mut restored = neri_playback::queue::PlayQueue::new();
        restored.set_tracks(q.tracks.clone(), q.current_index.unwrap());
        restored.toggle_shuffle();
        restored.restore_shuffle_sequence(&order);
        assert_eq!(restored.next().unwrap().url, first);
        restored.remove_inactive(1);
        assert_eq!(restored.next().unwrap().url, second);
        *q = old;
        self.act(Action::Go(Page::Queue), cx);
        println!(
            "PASS reversed multi-select, shuffle insertion, reorder, invalid snapshot, resume and removal"
        );
    }
    // Never apply a selection to new rows at old indices after a scan or search.
    pub(super) fn reconcile_batch(&mut self) {
        let s = self.shell.as_mut().unwrap();
        let Some(mut batch) = s.batch.take() else {
            return;
        };
        if batch.page == s.page && matches!(s.page, Page::Netease | Page::Stats) {
            if s.cloud.song_count() != 0 {
                s.batch = Some(batch);
            }
            return;
        }
        if s.visible.is_empty() || s.page != batch.page {
            return;
        }
        let mut urls = HashSet::new();
        for i in 0..s.visible.len() {
            if let Some(t) = self.item(i) {
                if batch.urls.contains(&t.url) {
                    urls.insert(t.url.clone());
                }
            }
        }
        if urls != batch.urls {
            batch.confirm = false;
            batch.urls = urls;
        }
        self.shell.as_mut().unwrap().batch = Some(batch);
    }

    pub(super) fn batch_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        let page = s.page;
        let cloud = matches!(page, Page::Netease | Page::Stats);
        let count = if cloud {
            s.cloud.song_count()
        } else {
            s.visible.len()
        };
        if matches!(op, Op::Begin) {
            s.batch = Some(Selection {
                page,
                urls: HashSet::new(),
                confirm: false,
            });
            return;
        }
        let Some(mut b) = s.batch.take() else { return };
        if page != b.page || matches!(op, Op::Cancel) {
            return;
        }
        let confirmed = b.confirm;
        b.confirm = false;
        match op {
            Op::Toggle(i) => {
                let key = if cloud {
                    s.cloud.song_key(i)
                } else {
                    self.item(i).map(|t| t.url.clone())
                };
                if let Some(key) = key {
                    if !b.urls.remove(&key) {
                        b.urls.insert(key);
                    }
                }
            }
            Op::All | Op::Invert => {
                let scope: HashSet<_> = if let Some(filtered) = s.filtered_selection() {
                    filtered.into_iter().collect()
                } else if cloud {
                    s.cloud
                        .filtered("")
                        .into_iter()
                        .filter_map(|i| s.cloud.song_key(i))
                        .collect()
                } else {
                    (0..count)
                        .filter_map(|i| self.item(i).map(|t| t.url.clone()))
                        .collect()
                };
                if matches!(op, Op::Invert) {
                    b.urls = b.urls.symmetric_difference(&scope).cloned().collect();
                } else if scope.is_subset(&b.urls) {
                    b.urls.retain(|url| !scope.contains(url));
                } else {
                    b.urls.extend(scope);
                }
            }
            Op::Remove if !confirmed => b.confirm = true,
            _ => {
                // Keep displayed order, independent of click order or HashSet iteration.
                let tracks: Vec<_> = if cloud {
                    s.cloud
                        .tracks()
                        .into_iter()
                        .filter(|t| b.urls.contains(&t.url))
                        .collect()
                } else {
                    (0..count)
                        .filter_map(|i| self.item(i))
                        .filter(|t| b.urls.contains(&t.url))
                        .cloned()
                        .collect()
                };
                if tracks.is_empty() {
                    return;
                }
                let s = self.shell.as_mut().unwrap();
                match op {
                    Op::Play => self.play_set(tracks, 0, false, cx),
                    Op::Next | Op::Append => {
                        if let Some(a) = &mut self.audio {
                            if s.resolving {
                                s.cancel_open();
                            }
                            s.show_notice(format!("已加入队列 · {} 首", tracks.len()), cx);
                            a.queue.enqueue_group(tracks, matches!(op, Op::Next));
                            s.resume.changed();
                        } else {
                            self.play_set(tracks, 0, false, cx);
                        }
                    }
                    Op::Favorite | Op::Playlist => {
                        let urls: Vec<_> = tracks.iter().map(|t| t.url.clone()).collect();
                        if cloud || matches!(page, Page::Explore | Page::Server | Page::Home) {
                            let mut known: HashSet<_> =
                                s.tracks.iter().map(|t| t.url.clone()).collect();
                            s.state.remote.retain(|t| !b.urls.contains(&t.url));
                            for t in tracks
                                .into_iter()
                                .filter(|t| t.source != TrackSource::Local)
                            {
                                if known.insert(t.url.clone()) {
                                    s.tracks.push(t.clone());
                                }
                                s.state.remote.push(t);
                            }
                        }
                        if matches!(op, Op::Favorite) {
                            let mut new = Vec::new();
                            for url in urls {
                                if !s.state.liked_url(&url) && s.state.favorites.insert(url.clone())
                                {
                                    new.push(url);
                                }
                            }
                            s.status = format!("新增喜欢 · {} 首", new.len());
                            let added: HashSet<_> = new.iter().collect();
                            s.state
                                .favorite_order
                                .retain(|u| s.state.favorites.contains(u) && !added.contains(u));
                            s.state.favorite_order.splice(..0, new);
                            s.save();
                        } else {
                            let song = urls
                                .iter()
                                .map(|u| s.state.heart_id(u))
                                .collect::<Option<Vec<_>>>()
                                .and_then(|ids| ids.first().copied());
                            s.show_picker(song, urls, false);
                        }
                    }
                    Op::Remove => {
                        match page {
                            Page::Recent => {
                                s.state.recent.retain(|u| !b.urls.contains(u));
                                s.state.played_at.retain(|u, _| !b.urls.contains(u));
                            }
                            Page::Favorites => {
                                s.state.favorites.retain(|u| !b.urls.contains(u));
                                s.state.favorite_order.retain(|u| !b.urls.contains(u));
                            }
                            Page::Lists => {
                                if let Some((_, songs)) =
                                    s.selected.and_then(|i| s.state.lists.get_mut(i))
                                {
                                    songs.retain(|u| !b.urls.contains(u));
                                }
                            }
                            _ => return,
                        }
                        s.save();
                    }
                    Op::Download if page == Page::Server => self.queue_downloads(tracks, cx),
                    _ => {}
                }
                self.refresh();
                return;
            }
        }
        if page != Page::Library || !b.urls.is_empty() {
            self.shell.as_mut().unwrap().batch = Some(b);
        }
    }
}
