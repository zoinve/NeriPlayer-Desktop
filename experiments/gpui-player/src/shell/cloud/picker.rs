use super::*;
use crate::shell::Action;
use std::time::Instant;

pub(in crate::shell) struct Picker {
    song: Option<u64>,
    epoch: u64,
    urls: Vec<String>,
    current: bool,
    pub(in crate::shell) opened: Instant,
    pub(in crate::shell) field: input::Field,
    closing: Option<Instant>,
}
impl Shell {
    #[cfg(all(windows, debug_assertions))]
    pub(in crate::shell) fn preview_picker(
        &mut self,
        data: Value,
        uid: u64,
        cx: &mut Context<Player>,
    ) {
        let mut lists = manage::parse_lists(&data, uid).unwrap();
        lists.retain(|l| l.editable);
        assert!(!lists.is_empty());
        for (i, list) in lists.iter_mut().enumerate() {
            list.name = format!("测试歌单 {}", i + 1);
            list.id = i as u64 + 1;
        }
        println!(
            "editable={} covers={} valid={}",
            lists.len(),
            lists.iter().filter(|l| !l.cover.is_empty()).count(),
            lists
                .iter()
                .filter(|l| crate::artwork::address(&l.cover).is_some())
                .count()
        );
        self.cloud = Cloud::default();
        self.cloud.account = Some((1, String::new()));
        self.cloud.set_playlists(lists, cx);
    }
    #[cfg(all(windows, debug_assertions))]
    pub(in crate::shell) fn open_preview_picker(&mut self) {
        self.show_picker(Some(1), vec![], false);
    }
    #[cfg(all(windows, debug_assertions))]
    pub(in crate::shell) fn picker_ready(&self) -> bool {
        if let Some((ready, total)) = self.cloud.library_art.preview_counts(&self.cloud.lists) {
            println!("picker thumbnails decoded={ready}/{total}");
            assert_eq!(ready, total);
            return true;
        }
        false
    }
    pub(in crate::shell) fn show_notice(&mut self, text: String, cx: &mut Context<Player>) {
        self.picker_notice = Some((Instant::now(), text));
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(2100))
                .await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }
    pub(in crate::shell) fn picker_current(&self, audio: Option<&Audio>) -> bool {
        self.picker.as_ref().is_some_and(|m| {
            !m.current || audio.and_then(|a| a.queue.current()).map(|t| &t.url) == m.urls.first()
        })
    }
    pub(in crate::shell) fn show_picker(
        &mut self,
        song: Option<u64>,
        urls: Vec<String>,
        current: bool,
    ) {
        if self.sheet.open {
            self.sheet.toggle();
        }
        self.cloud.notice.clear();
        if song.is_some() {
            self.cloud.library_art.retry_missing();
        } else {
            self.index_playlist_covers();
        }
        self.picker_notice = None;
        self.picker = Some(Picker {
            song,
            urls,
            current,
            epoch: self.cloud.epoch,
            opened: Instant::now(),
            field: Default::default(),
            closing: None,
        });
    }
    pub(in crate::shell) fn dismiss_picker(&mut self) {
        if let Some(m) = &mut self.picker {
            m.closing.get_or_insert_with(Instant::now);
        }
    }
    pub(in crate::shell) fn picker_matches(&self, id: u64, epoch: u64, a: Option<&Audio>) -> bool {
        self.picker.as_ref().is_some_and(|m| {
            m.closing.is_none()
                && m.song == Some(id)
                && m.epoch == epoch
                && epoch == self.cloud.epoch
                && (!m.current
                    || a.and_then(|a| a.queue.current())
                        .and_then(|t| self.state.heart_id(&t.url))
                        == Some(id))
        })
    }
    pub(in crate::shell) fn picker_songs(&self) -> Vec<u64> {
        let Some(m) = &self.picker else { return vec![] };
        if m.urls.is_empty() {
            return m.song.into_iter().collect();
        }
        let mut seen = std::collections::HashSet::new();
        m.urls
            .iter()
            .map(|u| self.state.heart_id(u))
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default()
            .into_iter()
            .filter(|id| seen.insert(*id))
            .collect()
    }
    pub(in crate::shell) fn create_and_pick(&mut self, cx: &mut Context<Player>) {
        let Some(m) = self
            .picker
            .as_ref()
            .filter(|m| m.song.is_none() && m.closing.is_none())
        else {
            return;
        };
        let name = m.field.value.trim();
        if name.is_empty() || self.state.lists.iter().any(|l| l.0 == name) {
            return;
        }
        self.state.lists.push((name.to_owned(), vec![]));
        self.pick_local(self.state.lists.len() - 1, cx);
    }
    pub(in crate::shell) fn pick_local(&mut self, index: usize, cx: &mut Context<Player>) {
        let Some(m) = self
            .picker
            .as_ref()
            .filter(|m| m.song.is_none() && m.closing.is_none())
        else {
            return;
        };
        let Some((name, items)) = self.state.lists.get_mut(index) else {
            return;
        };
        let mut seen: std::collections::HashSet<_> = items.iter().cloned().collect();
        let before = items.len();
        items.extend(m.urls.iter().filter(|u| seen.insert((*u).clone())).cloned());
        let text = if items.len() == before {
            format!("歌曲已在「{name}」中")
        } else {
            format!("已添加到「{name}」")
        };
        self.show_notice(text, cx);
        self.dismiss_picker();
        self.save();
    }
}

#[derive(gpui::IntoElement)]
struct Target(usize, u32, Div);
impl gpui::RenderOnce for Target {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = win.use_keyed_state(("picker-motion", self.0), cx, |_, _| {
            (
                false,
                std::cell::RefCell::new(chrome::Transition::default()),
            )
        });
        let (over, motion) = state.read(cx);
        let t = motion
            .borrow_mut()
            .sample(*over, 120., [0.25, 0.1, 0.25, 1.], win);
        self.2
            .id(("picker-target", self.0))
            .bg(rgba(self.1 << 8 | (t * 34.) as u32))
            .on_hover(move |over, win, cx| {
                state.update(cx, |s, _| s.0 = *over);
                win.refresh()
            })
    }
}

impl Player {
    pub(crate) fn picker_overlay(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let s = self.shell.as_mut()?;
        if s.picker.is_none() {
            let (at, text) = s.picker_notice.as_ref()?;
            let age = at.elapsed().as_secs_f32();
            if age >= 2.3 {
                s.picker_notice = None;
                return None;
            }
            let opacity = ((age - 0.16) / 0.15).min((2.3 - age) / 0.2).clamp(0., 1.);
            if opacity < 1. {
                win.request_animation_frame()
            }
            return Some(
                row()
                    .absolute()
                    .bottom(px(106.))
                    .w_full()
                    .justify_center()
                    .opacity(opacity)
                    .child(
                        div()
                            .max_w(relative(0.85))
                            .truncate()
                            .rounded_full()
                            .px_5()
                            .py_3()
                            .bg(rgba(0x272531f2))
                            .text_size(px(14.))
                            .text_color(rgb(0xffffff))
                            .shadow_lg()
                            .child(text.clone()),
                    ),
            );
        }
        let m = s.picker.as_ref()?;
        let end = m.closing;
        let entered = chrome::ease(
            (end.unwrap_or_else(Instant::now) - m.opened).as_secs_f32() / 0.24,
            [0.2, 0., 0., 1.],
        );
        let t = entered
            * end.map_or(1., |at| {
                1. - chrome::ease(at.elapsed().as_secs_f32() / 0.16, [0.4, 0., 1., 1.])
            });
        if end.is_some() && t <= 0. {
            s.picker = None;
            if s.picker_notice.is_some() {
                win.request_animation_frame();
            }
            return None;
        }
        if t < 1. || end.is_some() {
            win.request_animation_frame()
        }
        let accent = s.state.accent();
        let cloud = m.song.is_some();
        let mut header = row()
            .flex_none()
            .gap_2()
            .h(px(48.))
            .px_2()
            .child(symbol(21, 22.).text_color(rgb(accent)))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(18.))
                    .child(if cloud {
                        "添加到网易云歌单"
                    } else {
                        "添加到本地歌单"
                    }),
            );
        let mut body = column()
            .gap_1()
            .min_h_0()
            .id("picker-body")
            .overflow_y_scroll();
        let target =
            |i, cover: Div, name: String, count: Option<u64>, action, cx: &Context<Player>| {
                Target(
                    i,
                    accent,
                    row()
                        .flex_none()
                        .h(px(62.))
                        .gap_3()
                        .px_2()
                        .rounded(px(14.))
                        .cursor_pointer()
                        .child(cover)
                        .child(
                            column()
                                .min_w_0()
                                .flex_1()
                                .gap_1()
                                .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                                .when_some(count, |d, n| {
                                    d.child(
                                        div()
                                            .text_size(px(12.))
                                            .opacity(0.62)
                                            .child(format!("{n} 首歌曲")),
                                    )
                                }),
                        )
                        .child(div().opacity(0.6).text_size(px(20.)).child("＋"))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| {
                                cx.stop_propagation();
                                p.act(action, cx)
                            }),
                        ),
                )
            };
        let current = s.picker_current(self.audio.as_ref());
        let c = &mut s.cloud;
        let mut message = String::new();
        let mut create = None;
        if !current {
            message = "歌曲已切换，请重新选择".into();
        } else if let Some(song) = m.song {
            if !c.signed_in() || m.epoch != c.epoch {
                message = "请先登录网易云音乐".into();
            } else if c.writing {
                message = "正在更新歌单…".into();
            } else {
                header = header.child(button("刷新", false, Action::Manage(Change::Refresh), cx));
                message = c.notice.clone();
                let mut count = 0;
                for list in c.lists.iter().filter(|l| l.editable) {
                    let cover = c.library_art.playlist_art(&list.cover, 44., cx);
                    body = body.child(target(
                        count,
                        cover,
                        list.name.clone(),
                        list.count,
                        Action::Manage(Change::Collect(list.id, song, m.epoch)),
                        cx,
                    ));
                    count += 1;
                }
                if count == 0 && message.is_empty() {
                    message = "暂无可添加的自建歌单".into()
                }
            }
        } else {
            let editing = m.field.kind.is_some();
            header = header.child(button(
                if editing { "取消" } else { "新建" },
                false,
                Action::Edit(input::Kind::Create),
                cx,
            ));
            if editing {
                let name = m.field.value.trim();
                let duplicate = s.state.lists.iter().any(|l| l.0 == name);
                if duplicate {
                    message = "歌单名称已存在".into()
                }
                create = Some(
                    row()
                        .flex_none()
                        .gap_2()
                        .px_2()
                        .child(m.field.view(s.focus.clone(), cx))
                        .when_else(
                            name.is_empty() || duplicate,
                            |d| d.child(div().opacity(0.55).child("输入新歌单名称")),
                            |d| d.child(button("创建并添加", true, Action::Submit, cx)),
                        ),
                );
            } else if s.state.lists.is_empty() {
                message = "还没有本地歌单，点击「新建」即可添加".into()
            }
            for (i, (name, urls)) in s.state.lists.iter().enumerate() {
                let cover = match s.playlist_covers.get(name).map(String::as_str) {
                    Some(url) if url.starts_with("https://") || url.starts_with("http://") => {
                        c.large_art(Some(url), 44., cx)
                    }
                    local => library::local_art(local.filter(|p| !p.is_empty()), 44.),
                };
                body = body.child(target(
                    i,
                    cover,
                    name.clone(),
                    Some(urls.len() as u64),
                    Action::PickLocal(i),
                    cx,
                ));
            }
        }
        let size = win.viewport_size();
        let panel = column()
            .relative()
            .w(px((f32::from(size.width) - 32.).clamp(0., 440.)))
            .max_h(size.height * 0.78)
            .top(px((1. - t) * 16.))
            .p_4()
            .gap_2()
            .rounded(px(24.))
            .shadow_lg()
            .text_color(rgb(if s.state.light { 0x202027 } else { 0xf5f5fa }))
            .text_size(px(14.))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .size_full()
                    .child(crate::backdrop(
                        (s.state.card() << 8) | 0xb0,
                        24.,
                        32. * t,
                        1.42,
                    )),
            )
            .child(header.child(button("×", false, Action::ClosePicker, cx)))
            .children(create)
            .when(!message.is_empty(), |d| {
                d.child(div().p_3().opacity(0.75).child(message))
            })
            .child(body)
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation());
        Some(
            div()
                .absolute()
                .inset_0()
                .size_full()
                .occlude()
                .opacity(t)
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .size_full()
                        .child(crate::backdrop(0x00000055, 0., 7. * t, 1.05)),
                )
                .child(panel)
                .on_any_mouse_down(cx.listener(|p, _, _, cx| {
                    cx.stop_propagation();
                    p.act(Action::ClosePicker, cx)
                })),
        )
    }
}
