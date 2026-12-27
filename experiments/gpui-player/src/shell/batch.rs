use super::*;
use neri_model::TrackSource;

#[derive(Clone, Copy)]
pub(super) enum Op {
    Begin,
    Cancel,
    Toggle(usize),
    All,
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

impl Shell {
    pub(super) fn batch_toolbar(&self, count: usize, cx: &mut Context<Player>) -> Div {
        let Some(b) = &self.batch else {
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
                .child(format!("{count} 首歌曲"))
                .when(self.page != Page::Queue && self.adding.is_none(), |r| {
                    r.child(button("多选", false, Action::Batch(Op::Begin), cx))
                });
        };
        let all = b.urls.len() == count;
        row()
            .flex_wrap()
            .child(button("取消", false, Action::Batch(Op::Cancel), cx))
            .child(button(
                if all { "清空" } else { "全选" },
                all,
                Action::Batch(Op::All),
                cx,
            ))
            .child(format!("已选 {}", b.urls.len()))
            .when(!b.urls.is_empty(), |r| {
                r.child(button("播放", true, Action::Batch(Op::Play), cx))
                    .child(button("下一首播放", false, Action::Batch(Op::Next), cx))
                    .child(button("加入队列", false, Action::Batch(Op::Append), cx))
                    .child(button("加入歌单", false, Action::Batch(Op::Playlist), cx))
                    .when(self.page != Page::Favorites, |r| {
                        r.child(button("本地喜欢", false, Action::Batch(Op::Favorite), cx))
                    })
                    .when(self.page == Page::Server, |r| {
                        r.child(button("下载", false, Action::Batch(Op::Download), cx))
                    })
                    .when(
                        matches!(self.page, Page::Lists | Page::Recent | Page::Favorites),
                        |r| {
                            r.child(button(
                                if b.confirm { "确认移除" } else { "移除" },
                                b.confirm,
                                Action::Batch(Op::Remove),
                                cx,
                            ))
                        },
                    )
            })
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
            Op::All => {
                let all = b.urls.len() == count;
                b.urls.clear();
                if !all {
                    if cloud {
                        b.urls.extend(s.cloud.tracks().into_iter().map(|t| t.url));
                    } else {
                        b.urls
                            .extend((0..count).filter_map(|i| self.item(i).map(|t| t.url.clone())));
                    }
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
                            s.status = format!("已加入队列 · {} 首", tracks.len());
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
                            let before = s.state.favorites.len();
                            s.state.favorites.extend(urls);
                            s.status =
                                format!("新增喜欢 · {} 首", s.state.favorites.len() - before);
                            s.save();
                        } else {
                            s.adding = Some(urls);
                            s.reset_lists();
                            s.selected = None;
                            s.page = Page::Lists;
                            s.field = Default::default();
                        }
                    }
                    Op::Remove => {
                        match page {
                            Page::Recent => {
                                s.state.recent.retain(|u| !b.urls.contains(u));
                                s.state.played_at.retain(|u, _| !b.urls.contains(u));
                            }
                            Page::Favorites => s.state.favorites.retain(|u| !b.urls.contains(u)),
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
        self.shell.as_mut().unwrap().batch = Some(b);
    }
}
