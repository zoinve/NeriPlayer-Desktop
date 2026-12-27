use super::*;
pub(super) const PAGE_SIZE: usize = 24;

impl Local {
    pub(super) fn snapshot(a: &Audio) -> Self {
        let current = if a.queue.detached() {
            0
        } else {
            a.queue.current_index.unwrap_or(0)
        };
        let mut library = vec![];
        let mut index = 0;
        let tracks = if a.queue.detached() {
            a.queue
                .current()
                .map(std::slice::from_ref)
                .unwrap_or_default()
        } else {
            &a.queue.tracks
        };
        for (i, t) in tracks.iter().enumerate() {
            if t.source != neri_model::TrackSource::Local {
                continue;
            }
            if i == current {
                index = library.len()
            }
            let id = Uuid::new_v4().to_string();
            library.push((
                LanTrack {
                    stable_key: track_key("local", &id, None, None),
                    audio_id: id,
                    channel_id: "local".into(),
                    name: t.title.clone(),
                    artist: t.artist.clone(),
                    album: Some(t.album.clone()),
                    duration_ms: if i == current {
                        a.engine.duration_ms
                    } else {
                        t.duration_ms
                    } as i64,
                    ..Default::default()
                },
                t.clone(),
            ));
        }
        if library.len() > MAX_ENTRIES {
            library = vec![library.swap_remove(index)];
            index = 0
        }
        Self {
            library,
            index,
            position: a.engine.position_ms() as f64 / 1000.,
            playing: a.engine.is_playing,
            repeat: match a.queue.repeat_mode {
                RepeatMode::Off => 0,
                RepeatMode::One => 1,
                RepeatMode::All => 2,
            },
            shuffle: a.queue.shuffle,
        }
    }
}
pub(super) fn edit_message(mut edit: LanQueueEdit) -> LanMessage {
    edit.request_id
        .get_or_insert_with(|| Uuid::new_v4().simple().to_string());
    LanMessage {
        queue_edit: Some(edit),
        ..LanMessage::new("LAN_QUEUE_EDIT")
    }
}
pub(super) fn step(q: &LanQueueState, forward: bool) -> LanQueueEdit {
    LanQueueEdit {
        base_revision: q.revision,
        placement: Some(if forward { "next_force" } else { "previous" }.into()),
        ..LanQueueEdit::new("STEP")
    }
}
impl Session {
    pub(crate) fn queue(&self) -> Option<&LanQueueState> {
        self.link.as_ref()?.room.queue.as_ref()
    }
}
impl Link {
    pub(super) fn edit(&self, op: Op) {
        let Some(q) = self.room.queue.as_ref() else {
            return;
        };
        let mut edit = match op {
            Op::Step(forward) => step(q, forward),
            Op::Mode(shuffle) => LanQueueEdit {
                repeat_mode: (!shuffle).then_some((q.repeat_mode + 1) % 3),
                shuffle_enabled: shuffle.then_some(!q.shuffle_enabled),
                ..LanQueueEdit::new("MODE")
            },
            Op::Add(i) if self.host => {
                let Some((t, _)) = self.catalog.get(i) else {
                    return;
                };
                LanQueueEdit {
                    tracks: vec![t.clone()],
                    placement: Some("end".into()),
                    ..LanQueueEdit::new("INSERT")
                }
            }
            Op::Move(i, _) | Op::Select(i) | Op::Remove(i) => {
                let Some(e) = q.entries.get(i) else { return };
                match op {
                    Op::Remove(_) => LanQueueEdit {
                        ids: vec![e.id.clone()],
                        ..LanQueueEdit::new("REMOVE")
                    },
                    Op::Move(_, up) => {
                        let Some(anchor) =
                            q.entries.get(if up { i.wrapping_sub(1) } else { i + 1 })
                        else {
                            return;
                        };
                        LanQueueEdit {
                            target_id: Some(e.id.clone()),
                            anchor_id: Some(anchor.id.clone()),
                            placement: Some(if up { "before" } else { "after" }.into()),
                            ..LanQueueEdit::new("MOVE")
                        }
                    }
                    _ => LanQueueEdit {
                        target_id: Some(e.id.clone()),
                        ..LanQueueEdit::new("SELECT")
                    },
                }
            }
            _ => return,
        };
        edit.base_revision = q.revision;
        self.send(edit_message(edit))
    }
    pub(super) fn queue_view(&self, q: &LanQueueState, cx: &mut Context<Player>) -> Div {
        let can = self.host || self.room.permissions.seek;
        let mut root = column().gap_1().flex_none().child(
            row()
                .child(symbol(10, 20.))
                .child(format!("共享队列 · {} 首", q.entries.len()))
                .child(div().flex_1())
                .when(!can, |d| d.child("只读"))
                .when(can, |d| {
                    d.child(icon_button(12, false, Lan(Op::Step(false)), cx))
                        .child(icon_button(13, false, Lan(Op::Step(true)), cx))
                }),
        );
        let pages = q.entries.len().div_ceil(PAGE_SIZE);
        if pages > 1 {
            root = root.child(
                row()
                    .when(self.page > 0, |r| {
                        r.child(button("上一页", false, Lan(Op::Page(self.page - 1)), cx))
                    })
                    .child(format!("{} / {pages}", self.page + 1))
                    .when(self.page + 1 < pages, |r| {
                        r.child(button("下一页", false, Lan(Op::Page(self.page + 1)), cx))
                    }),
            );
        }
        for (i, e) in q
            .entries
            .iter()
            .enumerate()
            .skip(self.page * PAGE_SIZE)
            .take(PAGE_SIZE)
        {
            let active = Some(&e.id) == q.current_id.as_ref();
            let mut line = row()
                .h(px(40.))
                .px_2()
                .rounded_lg()
                .hover(|d| d.bg(rgba(0x9999ad20)))
                .when(active, |d| d.bg(rgba(0x9977ff28)))
                .child(
                    div()
                        .w(px(28.))
                        .text_sm()
                        .opacity(0.7)
                        .child((i + 1).to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(e.track.name.clone()),
                )
                .child(
                    div()
                        .max_w(px(120.))
                        .truncate()
                        .text_sm()
                        .opacity(0.65)
                        .child(e.track.artist.clone()),
                );
            if can {
                line = line
                    .child(icon_button(14, active, Lan(Op::Select(i)), cx))
                    .when(i > 0, |d| {
                        d.child(button("↑", false, Lan(Op::Move(i, true)), cx))
                    })
                    .when(i + 1 < q.entries.len(), |d| {
                        d.child(button("↓", false, Lan(Op::Move(i, false)), cx))
                    })
                    .child(button("移除", false, Lan(Op::Remove(i)), cx));
            }
            root = root.child(line)
        }
        if self.host {
            let present: std::collections::HashSet<_> =
                q.entries.iter().map(|e| &e.track.stable_key).collect();
            for (i, (t, _)) in self
                .catalog
                .iter()
                .enumerate()
                .filter(|(_, (t, _))| !present.contains(&t.stable_key))
            {
                root = root.child(
                    row()
                        .child(div().flex_1().truncate().child(t.name.clone()))
                        .child(button("重新加入", false, Lan(Op::Add(i)), cx)),
                )
            }
        }
        root
    }
}
