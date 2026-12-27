use super::*;
use std::time::Instant;

const ROW: f32 = 54.;
const STANDARD: [f32; 4] = [0.2, 0., 0., 1.];

#[derive(Default)]
pub(super) struct Panel {
    heartbeat_probe: Option<std::rc::Rc<std::cell::Cell<u8>>>,
    pub(super) row_probe: Option<home::motion::RowProbe>,
    open: bool,
    transition: Option<(Instant, f32, f32)>,
    original: bool,
    list: UniformListScrollHandle,
    last: Option<(usize, Option<usize>, Option<usize>, bool)>,
    center: Option<(Instant, f32)>,
    drag: Option<Drag>,
    sort_focus: Option<(usize, TrackInfo)>,
    menu: Option<(usize, Point<Pixels>, TrackInfo)>,
}

struct Drag {
    from: usize,
    y: f32,
    grab: f32,
    snapshot: Vec<(String, String)>,
}

fn same(a: &TrackInfo, b: &TrackInfo) -> bool {
    a.source == b.source && a.id == b.id && a.url == b.url
}

impl Panel {
    pub(super) fn heartbeat_ready(&self) -> bool {
        self.heartbeat_probe.as_ref().is_none_or(|v| v.get() == 3)
    }
    fn badge(
        &self,
        t: &TrackInfo,
        accent: u32,
        reduce: bool,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> impl IntoElement + use<> {
        let id = SharedString::from(format!("qi-heartbeat-{}-{}", t.url, reduce));
        let start = win.use_keyed_state(id.clone(), cx, |_, _| {
            #[cfg(windows)]
            let reduced = desktop::reduced_motion();
            #[cfg(not(windows))]
            let reduced = false;
            (Instant::now(), reduced)
        });
        let (since, reduced) = *start.read(cx);
        let ms = since.elapsed().as_secs_f32() * 1000.;
        let progress = if reduce || (reduced && self.heartbeat_probe.is_none()) || ms >= 420. {
            1.
        } else {
            win.request_animation_frame();
            ease(ms / 420., [0.22, 1., 0.36, 1.])
        };
        let scale = 0.4 + 0.6 * progress;
        row()
            .id(id)
            .size(px(14.))
            .flex_none()
            .justify_center()
            .mr(px(6.))
            .tooltip(|_, cx| cx.new(|_| batch::Hint("心动推荐")).into())
            .child(heartbeat::icon(accent, 14. * scale).opacity(progress))
            .when_some(self.heartbeat_probe.clone(), |d, probe| {
                let sample = canvas(|_, _, _| (), move |b, _, win, _| {
                    if !win.content_mask().bounds.contains(&b.center()) {
                        return;
                    }
                    match probe.get() {
                        0 => {
                            assert!(progress < 0.3);
                            probe.set(1)
                        }
                        1 if ms >= 40. && ms < 350. => {
                            assert!(progress > 0. && progress < 1. && scale > 0.4 && scale < 1.);
                            println!("PASS heartbeat painted middle {ms:.1}ms opacity={progress:.4} scale={scale:.4}");
                            probe.set(2);
                        }
                        2 if ms >= 420. => {
                            assert_eq!((progress, scale), (1., 1.));
                            println!("PASS heartbeat settled {ms:.1}ms 14px + 6px gap");
                            probe.set(3);
                        }
                        _ => {}
                    }
                });
                d.relative().child(sample.absolute().size_full())
            })
    }
    pub(super) fn dismiss_menu(&mut self) -> bool {
        self.menu.take().is_some()
    }
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn blocks_input(&self) -> bool {
        self.open || self.transition.is_some()
    }

    pub(super) fn toggle(&mut self) {
        if self.open {
            self.close();
        } else {
            let (x, alpha) = self.progress();
            self.transition = Some((Instant::now(), x, alpha));
            self.open = true;
            self.original = false;
            self.last = None;
        }
    }

    pub(super) fn close(&mut self) {
        if self.open {
            let (x, alpha) = self.progress();
            self.transition = Some((Instant::now(), x, alpha));
            self.open = false;
            self.drag = None;
            self.sort_focus = None;
            self.menu = None;
            self.center = None;
        }
    }

    fn progress(&self) -> (f32, f32) {
        let Some((start, x, alpha)) = self.transition else {
            return if self.open { (1., 1.) } else { (0., 0.) };
        };
        let ms = start.elapsed().as_secs_f32() * 1000.;
        let (end, duration, curve) = if self.open {
            (1., 300., [0.05, 0.7, 0.1, 1.])
        } else {
            (0., 200., [0.3, 0., 0.8, 0.15])
        };
        (
            x + (end - x) * ease(ms / duration, curve),
            alpha + (end - alpha) * ease(ms / 260., STANDARD),
        )
    }

    fn locate(&mut self) {
        self.center = Some((
            Instant::now(),
            self.list.0.borrow().base_handle.offset().y.into(),
        ));
    }

    fn follow(
        &mut self,
        count: usize,
        current: Option<usize>,
        display: Option<usize>,
        shuffled: bool,
        win: &mut Window,
    ) {
        let key = (count, current, display, shuffled);
        if self.sort_focus.is_some() {
            // A move can also change the playing index. Keep the handle in view.
            self.last = Some(key);
            return;
        }
        if self.last != Some(key) && self.menu.is_none() && self.drag.is_none() {
            if let Some(index) = display {
                if self.last.is_none_or(|k| k.0 == 0) {
                    self.list
                        .scroll_to_item_strict(index, ScrollStrategy::Center);
                } else {
                    self.locate();
                }
            }
            self.last = Some(key);
        }
        if let (Some(index), Some((start, from))) = (display, self.center) {
            let scroll = self.list.0.borrow().base_handle.clone();
            let height = f32::from(scroll.bounds().size.height);
            let end = (height * 0.5 - (index as f32 + 0.5) * ROW)
                .clamp((height - count as f32 * ROW).min(0.), 0.);
            let t = start.elapsed().as_secs_f32() / 0.32;
            scroll.set_offset(point(px(0.), px(from + (end - from) * ease(t, STANDARD))));
            if t < 1. {
                win.request_animation_frame();
            } else {
                self.center = None;
            }
        }
    }

    fn target(&self, y: f32, from: usize, count: usize) -> usize {
        let scroll = self.list.0.borrow().base_handle.clone();
        let position = y - f32::from(scroll.bounds().origin.y + scroll.offset().y);
        let before = (position / ROW).round() as usize;
        (before - usize::from(before > from)).min(count.saturating_sub(1))
    }

    fn drag_position(&self, win: &mut Window) -> Option<(usize, usize, f32)> {
        let d = self.drag.as_ref()?;
        let scroll = self.list.0.borrow().base_handle.clone();
        let y = d.y - f32::from(scroll.bounds().origin.y);
        let height = f32::from(scroll.bounds().size.height);
        let step = ((48. - y).max(0.) - (y + 48. - height).max(0.)).clamp(-48., 48.) / 3.;
        let old = f32::from(scroll.offset().y);
        let new = (old + step).clamp(-f32::from(scroll.max_offset().y).max(0.), 0.);
        if old != new {
            scroll.set_offset(point(px(0.), px(new)));
            win.request_animation_frame();
        }
        Some((
            d.from,
            self.target(d.y, d.from, d.snapshot.len()),
            (y - d.grab).clamp(0., (height - ROW).max(0.)),
        ))
    }
}

#[derive(Clone, Copy)]
enum Op {
    Play,
    Next,
    Append,
    Download,
    Remove,
    Clear,
    Move(usize),
}

impl Player {
    pub(super) fn verify_heartbeat(&mut self) {
        let q = &mut self.audio.as_mut().unwrap().queue;
        let mut t = q.current().unwrap().clone();
        t.title = "海边的风".into();
        t.artist = "隔离样本".into();
        t.id = "990001".into();
        t.url = "netease:990001".into();
        t.source = neri_model::TrackSource::Netease;
        t.duration_ms = 210000;
        let original = q.tracks.len();
        q.heartbeat = Some(Default::default());
        assert_eq!(
            q.insert_heartbeat(vec![t.clone(), t.clone(), q.tracks[0].clone()]),
            1
        );
        assert!(same(&q.tracks[1], &t));
        q.move_track(1, 2);
        assert!(
            q.heartbeat
                .as_ref()
                .unwrap()
                .inserted
                .contains(&q.tracks[2].url)
        );
        q.remove_inactive(2);
        assert!(q.heartbeat.as_ref().unwrap().inserted.is_empty());
        assert_eq!(q.insert_heartbeat(vec![t.clone()]), 1);
        q.stop_heartbeat();
        assert_eq!(q.tracks.len(), original);
        q.heartbeat = Some(Default::default());
        let mut pinned = t.clone();
        pinned.url = "netease:990002".into();
        pinned.id = "990002".into();
        q.enqueue_group(vec![pinned.clone()], true);
        assert_eq!(q.insert_heartbeat(vec![t.clone()]), 1);
        assert_eq!(q.tracks[1].url, pinned.url);
        assert_eq!(q.tracks[2].url, t.url);
        q.stop_heartbeat();
        assert_eq!(q.tracks[1].url, pinned.url);
        q.remove_inactive(1);
        assert_eq!(q.tracks.len(), original);
        q.heartbeat = Some(Default::default());
        assert_eq!(q.insert_heartbeat(vec![t]), 1);
        self.shell.as_mut().unwrap().queue_panel.heartbeat_probe = Some(Default::default());
        println!(
            "PASS heartbeat insertion, pinned next, dedup, reorder, remove and disable preserve ordinary rows"
        );
    }
    pub(super) fn verify_queue_panel(&mut self, cx: &mut Context<Self>) {
        // The earlier removal test leaves only the playing track.
        let other = self
            .shell
            .as_ref()
            .unwrap()
            .tracks
            .iter()
            .find(|t| {
                t.source == neri_model::TrackSource::Local
                    && !same(t, self.audio.as_ref().unwrap().queue.current().unwrap())
            })
            .unwrap()
            .clone();
        self.audio
            .as_mut()
            .unwrap()
            .queue
            .enqueue_group(vec![other], false);
        let old = self.audio.as_ref().unwrap().queue.clone();
        let current = old.current().unwrap().clone();
        let n = old.tracks.len();
        self.queue_op(0, Op::Append, cx);
        assert_eq!(self.audio.as_ref().unwrap().queue.tracks.len(), n);
        assert!(self.queue_sort_key("tab", cx));
        assert!(self.queue_sort_key("down", cx));
        let q = &self.audio.as_ref().unwrap().queue;
        assert_eq!(q.current_index, Some(1));
        assert!(same(q.current().unwrap(), &current));
        assert!(self.queue_sort_key("up", cx));
        let q = &self.audio.as_ref().unwrap().queue;
        assert_eq!(q.current_index, old.current_index);
        assert_eq!(q.tracks.len(), n);
        assert!(q.tracks.iter().zip(&old.tracks).all(|(a, b)| same(a, b)));
        let playing = self.audio.as_ref().unwrap().engine.is_playing;
        self.queue_op(old.current_index.unwrap(), Op::Remove, cx);
        let q = &self.audio.as_ref().unwrap().queue;
        assert!(q.detached() && q.tracks.len() == n - 1 && same(q.current().unwrap(), &current));
        self.queue_op(0, Op::Clear, cx);
        let a = self.audio.as_mut().unwrap();
        assert!(a.queue.tracks.is_empty() && a.queue.current_index.is_none());
        assert!(same(a.queue.current().unwrap(), &current));
        assert_eq!(a.engine.is_playing, playing);
        a.queue = old;
        self.shell.as_mut().unwrap().queue_panel.sort_focus = None;
        self.shell.as_mut().unwrap().queue_panel.row_probe =
            Some(home::motion::RowProbe::new("queue more opacity/background"));
        println!(
            "PASS queue dedup, keyboard reorder, removal and clear preserve decoder and playing track"
        );
    }
    fn queue_op(&mut self, index: usize, op: Op, cx: &mut Context<Self>) {
        let (Some(s), Some(a)) = (&mut self.shell, &mut self.audio) else {
            return;
        };
        if !s.queue_panel.open || s.lan.active() {
            return;
        }
        let Some(track) = a.queue.tracks.get(index) else {
            return;
        };
        if let Some((slot, _, ref saved)) = s.queue_panel.menu.take()
            && (index != slot || !same(saved, track))
        {
            cx.notify();
            return;
        }
        cx.notify();
        // Every panel row is already queued; append is idempotent.
        if matches!(op, Op::Append) {
            return;
        }
        if s.resolving && !matches!(op, Op::Clear | Op::Download) {
            s.cancel_open();
        }
        match op {
            Op::Download => {
                let track = track.clone();
                return self.queue_downloads(vec![track], cx);
            }
            Op::Clear => {
                s.cancel_open();
                s.mods.radio = None;
                s.resume.clear();
                s.queue_panel.center = None;
                a.queue.clear_upcoming();
            }
            Op::Remove if a.queue.tracks.len() == 1 => {
                s.finish_listen(false);
                s.flush_meter(true, false);
                s.cancel_open();
                s.mods.radio = None;
                s.outgoing = None;
                s.resume.clear();
                s.queue_panel.center = None;
                s.expanded = false;
                s.player_comments.close();
                if s.sheet.open {
                    s.sheet.toggle();
                }
                self.audio = None;
                self.refresh();
                return;
            }
            Op::Remove if a.queue.current_index != Some(index) => a.queue.remove_inactive(index),
            Op::Remove => {
                s.mods.radio = None;
                a.queue.remove_selected(index);
            }
            Op::Play => {
                let mut queue = a.queue.list.clone();
                let order = queue.shuffle_sequence().to_vec();
                queue.current_index = Some(index);
                queue.restore_shuffle_sequence(&order);
                let ms = queue
                    .current()
                    .filter(|_| s.state.prefs.long_form)
                    .map_or(0, |t| s.resume.bookmark(t));
                s.mods.radio = None;
                self.open_at(queue, false, ms, cx);
                return;
            }
            Op::Move(to) => a.queue.move_track(index, to),
            Op::Next => {
                let next = track.clone();
                a.queue.enqueue_group(vec![next], true);
            }
            Op::Append => unreachable!(),
        }
        s.resume.changed();
        if s.page == Page::Queue {
            self.refresh();
        }
    }

    pub(super) fn queue_sort_key(&mut self, key: &str, cx: &mut Context<Player>) -> bool {
        let (Some(s), Some(a)) = (&mut self.shell, &self.audio) else {
            return false;
        };
        let panel = &mut s.queue_panel;
        let q = &a.queue;
        let count = q.tracks.len();
        if !panel.open
            || s.lan.active()
            || panel.menu.is_some()
            || panel.drag.is_some()
            || count < 2
            || (q.shuffle && !panel.original)
        {
            return false;
        }
        // Virtual rows are recycled, so keep handle focus on the panel.
        let focused = panel
            .sort_focus
            .as_ref()
            .and_then(|(i, saved)| q.tracks.get(*i).filter(|t| same(t, saved)).map(|_| *i));
        let (from, to) = match (key, focused) {
            ("tab", index) => {
                let i = index.map_or_else(
                    || q.current_index.unwrap_or(0).min(count - 1),
                    |i| (i + 1) % count,
                );
                (i, i)
            }
            ("up", Some(i)) => (i, i.saturating_sub(1)),
            ("down", Some(i)) => (i, (i + 1).min(count - 1)),
            _ => return false,
        };
        panel.center = None;
        panel.sort_focus = Some((to, q.tracks[from].clone()));
        panel.list.scroll_to_item(to, ScrollStrategy::Center);
        if from != to {
            self.queue_op(from, Op::Move(to), cx);
        }
        cx.notify();
        true
    }

    fn finish_queue_drag(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(s) = self.shell.as_mut() else { return };
        let panel = &mut s.queue_panel;
        let Some(d) = panel.drag.take() else { return };
        cx.notify();
        let Some(a) = &self.audio else { return };
        if (a.queue.shuffle && !panel.original)
            || !d.snapshot.iter().map(|(id, url)| (id, url)).eq(a
                .queue
                .tracks
                .iter()
                .map(|t| (&t.id, &t.url)))
        {
            return;
        }
        let to = panel.target(e.position.y.into(), d.from, d.snapshot.len());
        panel.sort_focus = Some((to, a.queue.tracks[d.from].clone()));
        if to != d.from {
            self.queue_op(d.from, Op::Move(to), cx);
        }
    }
}

fn menu_handler(
    index: usize,
    cx: &Context<Player>,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |p, e: &MouseDownEvent, _, cx| {
        cx.stop_propagation();
        if let Some(track) = p.audio.as_ref().and_then(|a| a.queue.tracks.get(index)) {
            let panel = &mut p.shell.as_mut().unwrap().queue_panel;
            if !panel.open {
                return;
            }
            panel.sort_focus = None;
            panel.menu = Some((index, e.position, track.clone()));
            panel.center = None;
            cx.notify();
        }
    })
}

impl Shell {
    fn queue_row(
        &mut self,
        audio: &Audio,
        visible: usize,
        shuffled: bool,
        ghost: bool,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Option<Div> {
        let q = &audio.queue;
        let index = if shuffled {
            *q.shuffle_sequence().get(visible)?
        } else {
            visible
        };
        let t = q.tracks.get(index)?;
        let recommended = q
            .heartbeat
            .as_ref()
            .is_some_and(|h| h.inserted.contains(&t.url));
        let active = !q.detached() && q.current_index == Some(index);
        let artist = song_row::artist(&t.artist);
        let accent = self.state.accent();
        let badge = recommended.then(|| {
            self.queue_panel
                .badge(t, accent, ghost || self.state.system.economy, win, cx)
        });
        let can_drag = !shuffled && q.tracks.len() > 1;
        let focused = self
            .queue_panel
            .sort_focus
            .as_ref()
            .is_some_and(|(i, _)| *i == index);
        let art = if t.source == neri_model::TrackSource::Local {
            library::local_art(t.cover_url.as_deref(), 38.)
        } else {
            self.cloud.large_art(t.cover_url.as_deref(), 38., cx)
        };
        let number = if active && audio.engine.is_playing && !ghost {
            recent::equalizer(audio.raw as f32, accent)
        } else {
            div()
                .text_size(px(12.))
                .opacity(0.68)
                .child((visible + 1).to_string())
        };
        let key = visible * 2 + ghost as usize;
        let hover = win.use_keyed_state(("queue-tools", key), cx, |_, _| {
            (
                [false; 4],
                std::cell::RefCell::new(std::array::from_fn::<_, 8, _>(|_| {
                    chrome::Transition::default()
                })),
            )
        });
        let listen = |i: usize| {
            let hover = hover.clone();
            move |over: &bool, win: &mut Window, cx: &mut App| {
                hover.update(cx, |v, _| v.0[i] = *over);
                win.refresh();
            }
        };
        let (over, motion) = hover.read(cx);
        let probe = self
            .queue_panel
            .row_probe
            .as_ref()
            .filter(|_| visible == 0 && !ghost);
        let over = probe.map_or(*over, |probe| [probe.over(), false, probe.over(), false]);
        let mut motion = motion.borrow_mut();
        let ease = [0.25, 0.1, 0.25, 1.];
        let highlight = motion[6].sample(active, 150., ease, win);
        let hover_fill = motion[7].sample(over[0], 150., ease, win);
        let fg = if self.state.light { 0x1d1d1f } else { 0xf2f2f5 };
        let fill = appearance::mix(0x888899, accent, highlight);
        let alpha = 36. * hover_fill * (1. - highlight) + 26. * highlight;
        let mut tool = |i: usize, icon| {
            let enabled = i != 0 || can_drag;
            let hot = enabled && over[i + 1];
            let target = if !enabled {
                0.2
            } else if hot || (i == 0 && (focused || ghost)) {
                1.
            } else if i == 0 || over[0] {
                0.6
            } else {
                0.
            };
            let opacity = motion[i].value(target, 150., ease, win);
            let fill = motion[i + 3].sample(hot, 150., ease, win);
            row()
                .id(("queue-tool", key * 3 + i))
                .size(px(28.))
                .flex_none()
                .justify_center()
                .rounded_full()
                .opacity(opacity)
                .bg(rgba(0x88889900 | (fill * 41.) as u32))
                .when(i != 0, |d| d.cursor_pointer())
                .when(i == 0 && enabled, |d| d.cursor_grab())
                .when(!enabled, |d| d.cursor_default())
                .on_hover(listen(i + 1))
                .when_some(probe.filter(|_| i == 1), |d, p| {
                    d.relative().child(p.sample([opacity, fill]))
                })
                .child(symbol(icon, 16.))
        };
        let body = row()
            .id(("queue-row", key))
            .on_hover(listen(0))
            .w_full()
            .h(px(ROW))
            .flex_none()
            .gap(px(10.))
            .px(px(10.))
            .rounded(px(12.))
            .cursor_pointer()
            .text_size(px(13.))
            .bg(rgba(fill << 8 | alpha.round() as u32))
            .child(row().w(px(24.)).flex_none().justify_center().child(number))
            .child(
                div()
                    .size(px(38.))
                    .flex_none()
                    .rounded(px(8.))
                    .overflow_hidden()
                    .child(art),
            )
            .child(
                column()
                    .flex_1()
                    .min_w_0()
                    .child(
                        row().gap_0().min_w_0().children(badge).child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .line_height(px(20.))
                                .text_color(rgb(appearance::mix(fg, accent, highlight)))
                                .child(t.title.clone()),
                        ),
                    )
                    .when(!artist.is_empty(), |d| {
                        d.child(
                            div()
                                .truncate()
                                .opacity(0.65)
                                .text_size(px(12.))
                                .line_height(px(17.))
                                .child(artist.to_owned()),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .opacity(0.65)
                    .text_size(px(12.))
                    .child(time(t.duration_ms)),
            )
            .child(
                row()
                    .gap_0()
                    .flex_none()
                    .child(
                        tool(0, 87)
                            .when(focused, |d| {
                                d.border_2()
                                    .border_color(rgb(accent))
                                    .text_color(rgb(accent))
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    if !can_drag {
                                        return;
                                    }
                                    let Some(a) = &p.audio else { return };
                                    let panel = &mut p.shell.as_mut().unwrap().queue_panel;
                                    if !panel.open {
                                        return;
                                    }
                                    panel.sort_focus = None;
                                    let scroll = panel.list.0.borrow().base_handle.clone();
                                    let y = f32::from(e.position.y);
                                    panel.center = None;
                                    panel.drag = Some(Drag {
                                        from: index,
                                        y,
                                        grab: y
                                            - f32::from(
                                                scroll.bounds().origin.y + scroll.offset().y,
                                            )
                                            - index as f32 * ROW,
                                        snapshot: a
                                            .queue
                                            .tracks
                                            .iter()
                                            .map(|t| (t.id.clone(), t.url.clone()))
                                            .collect(),
                                    });
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(tool(1, 88).on_mouse_down(MouseButton::Left, menu_handler(index, cx)))
                    .child(tool(2, 76).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| {
                            cx.stop_propagation();
                            p.shell.as_mut().unwrap().queue_panel.sort_focus = None;
                            p.queue_op(index, Op::Remove, cx);
                        }),
                    )),
            )
            .on_mouse_down(MouseButton::Right, menu_handler(index, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, _, _, cx| {
                    cx.stop_propagation();
                    p.shell.as_mut().unwrap().queue_panel.sort_focus = None;
                    p.queue_op(index, Op::Play, cx);
                }),
            );
        Some(div().w_full().h(px(ROW)).child(body))
    }

    pub(super) fn queue_overlay(
        &mut self,
        audio: Option<&Audio>,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Option<AnyElement> {
        let light = self.state.light;
        let surface = self.state.tinted(if light { 0xffffff } else { 0x1b1b1e });
        let fg = if light { 0x1d1d1f } else { 0xf2f2f5 };
        let accent = self.state.accent();
        let panel = &mut self.queue_panel;
        if self.lan.active() {
            panel.close();
        }
        let (slide, alpha) = panel.progress();
        if !panel.open && slide == 0. && alpha == 0. {
            panel.transition = None;
            return None;
        }
        if panel.transition.is_some() {
            if panel.open && slide == 1. && alpha == 1. {
                panel.transition = None;
            } else {
                win.request_animation_frame();
            }
        }
        let width = (f32::from(win.viewport_size().width) - 20.).clamp(0., 400.);
        let height = f32::from(win.viewport_size().height);
        let queue = audio.map(|a| &a.queue);
        let count = queue.map_or(0, |q| q.tracks.len());
        let current = queue
            .filter(|q| !q.detached())
            .and_then(|q| q.current_index);
        let random =
            queue.is_some_and(|q| q.shuffle && count > 0 && q.shuffle_sequence().len() == count);
        let shuffled = random && !panel.original;
        if shuffled
            || count < 2
            || panel.sort_focus.as_ref().is_some_and(|(i, saved)| {
                !queue
                    .and_then(|q| q.tracks.get(*i))
                    .is_some_and(|t| same(t, saved))
            })
        {
            panel.sort_focus = None;
        }
        let display = if shuffled {
            queue?
                .shuffle_sequence()
                .iter()
                .position(|&i| Some(i) == current)
        } else {
            current
        };
        if shuffled
            || panel
                .drag
                .as_ref()
                .is_some_and(|d| d.snapshot.len() != count)
        {
            panel.drag = None;
        }
        if let Some((i, _, saved)) = &panel.menu
            && !queue
                .and_then(|q| q.tracks.get(*i))
                .is_some_and(|t| same(t, saved))
        {
            panel.menu = None;
        }
        if panel.open {
            panel.follow(count, current, display, shuffled, win);
        }
        let drag = panel.drag_position(win);
        let handle = panel.list.clone();
        let error = if light { 0xba1a1a } else { 0xffb4ab };
        let on_accent = appearance::button_colors(cx).1;
        let mut control = |id: &'static str, enabled: bool, clear: bool| {
            let state = win.use_keyed_state(id, cx, |_, _| {
                (
                    false,
                    std::cell::RefCell::new(chrome::Transition::default()),
                )
            });
            let (over, motion) = state.read(cx);
            let hover =
                motion
                    .borrow_mut()
                    .sample(enabled && *over, 150., [0.25, 0.1, 0.25, 1.], win);
            let (color, opacity) = if clear { (error, 26.) } else { (0x888899, 36.) };
            row()
                .id(id)
                .flex_none()
                .justify_center()
                .rounded_full()
                .when(!clear, |d| d.size(px(36.)))
                .when(enabled, |d| d.cursor_pointer())
                .when(!enabled, |d| d.cursor_default().opacity(0.3))
                .bg(rgba(color << 8 | (opacity * hover) as u32))
                .on_hover(move |over, win, cx| {
                    state.update(cx, |s, _| s.0 = *over);
                    win.refresh();
                })
        };
        let locate = control("queue-locate", current.is_some(), false);
        let clear = control("queue-clear", true, true);
        let close = control("queue-close", true, false);
        let header = row()
            .flex_none()
            .gap(px(8.))
            .px(px(20.))
            .h(px(69.))
            .border_b_1()
            .border_color(rgba(0x88889926))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(18.))
                    .child("播放队列"),
            )
            .child(
                div()
                    .rounded_full()
                    .px_2()
                    .py(px(2.))
                    .min_w(px(24.))
                    .text_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(12.))
                    .bg(rgb(accent))
                    .text_color(rgb(on_accent))
                    .child(count.to_string()),
            )
            .child(div().flex_1())
            .child(locate.child(symbol(89, 20.)).when(current.is_some(), |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| {
                        let panel = &mut p.shell.as_mut().unwrap().queue_panel;
                        if !panel.open {
                            return;
                        }
                        panel.sort_focus = None;
                        panel.locate();
                        cx.notify();
                    }),
                )
            }))
            .when(count > 0, |r| {
                r.child(
                    clear
                        .px(px(12.))
                        .py(px(6.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(error))
                        .child("清空")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, _, cx| p.queue_op(0, Op::Clear, cx)),
                        ),
                )
            })
            .child(close.child(symbol(76, 21.)).on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, _, _, cx| {
                    p.shell.as_mut().unwrap().queue_panel.close();
                    cx.notify();
                }),
            ));
        let mut sheet = column()
            .absolute()
            .top(px(42.))
            .bottom(px(10.))
            .w(px(width))
            .right(px(10. - (1. - slide) * width))
            .rounded(px(24.))
            .shadow_lg()
            .overflow_hidden()
            .bg(rgb(surface))
            .border_1()
            .border_color(rgba(0x88889926))
            .child(header)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        if random && count > 0 {
            sheet = sheet.child(
                row()
                    .flex_none()
                    .h(px(42.))
                    .px(px(20.))
                    .text_size(px(12.))
                    .justify_between()
                    .child(if shuffled {
                        "播放顺序"
                    } else {
                        "原始顺序"
                    })
                    .child(
                        row()
                            .gap_1()
                            .text_color(rgb(accent))
                            .cursor_pointer()
                            .child(symbol(if shuffled { 43 } else { 18 }, 16.))
                            .child(if shuffled {
                                "显示原始顺序"
                            } else {
                                "显示播放顺序"
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|p, _, _, cx| {
                                    let panel = &mut p.shell.as_mut().unwrap().queue_panel;
                                    if !panel.open {
                                        return;
                                    }
                                    panel.sort_focus = None;
                                    panel.original = !panel.original;
                                    panel.drag = None;
                                    cx.notify();
                                }),
                            ),
                    ),
            );
        }
        if count == 0 {
            sheet = sheet.child(
                column()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .opacity(0.55)
                    .child(symbol(6, 36.).opacity(0.4))
                    .child("播放队列为空"),
            );
        } else {
            let list = uniform_list(
                "queue-panel-list",
                count,
                cx.processor(move |p, range: std::ops::Range<usize>, win, cx| {
                    range
                        .filter_map(|i| {
                            let mut item = p.shell.as_mut()?.queue_row(
                                p.audio.as_ref()?,
                                i,
                                shuffled,
                                false,
                                win,
                                cx,
                            )?;
                            if let Some((from, to, _)) = drag {
                                if from == i {
                                    item = item.opacity(0.);
                                } else if to == i {
                                    item = item.relative().child(
                                        div()
                                            .absolute()
                                            .left(px(10.))
                                            .right(px(10.))
                                            .h(px(2.))
                                            .bg(rgb(accent))
                                            .when(to < from, |d| d.top_0())
                                            .when(to > from, |d| d.bottom_0()),
                                    );
                                }
                            }
                            Some(item)
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&handle)
            .size_full();
            let mut body = div()
                .relative()
                .flex_1()
                .min_h_0()
                .m(px(8.))
                .overflow_hidden()
                .child(list)
                .on_scroll(
                    cx.listener(|p, _, _, _| p.shell.as_mut().unwrap().queue_panel.center = None),
                );
            if let Some((from, _, top)) = drag
                && let Some(item) = self.queue_row(audio?, from, false, true, win, cx)
            {
                body = body.child(
                    div()
                        .absolute()
                        .top(px(top))
                        .w_full()
                        .rounded(px(12.))
                        .shadow_md()
                        .bg(rgb(appearance::mix(surface, fg, 0.09)))
                        .child(item),
                );
            }
            sheet = sheet.child(body);
        }
        let mut root = div()
            .absolute()
            .inset_0()
            .occlude()
            .overflow_hidden()
            .text_color(rgb(fg))
            .text_size(px(14.))
            .bg(rgba((alpha * 61.).round() as u32))
            .child(sheet)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, _, _, cx| {
                    cx.stop_propagation();
                    p.shell.as_mut().unwrap().queue_panel.close();
                    cx.notify();
                }),
            )
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_mouse_move(cx.listener(|p, e: &MouseMoveEvent, _, cx| {
                let panel = &mut p.shell.as_mut().unwrap().queue_panel;
                if let Some(d) = &mut panel.drag {
                    if e.dragging() {
                        d.y = e.position.y.into();
                    } else {
                        panel.drag = None;
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Player::finish_queue_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Player::finish_queue_drag));
        if !self.queue_panel.open {
            // Keep painting the outgoing sheet, but shield its controls and scroll list.
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .on_scroll(|_, _, cx| cx.stop_propagation()),
            );
        } else if let Some((index, pos, track)) = &self.queue_panel.menu {
            let index = *index;
            let x = f32::from(pos.x)
                .min(f32::from(win.viewport_size().width) - 188.)
                .max(0.);
            let y = f32::from(pos.y).min(height - 204.).max(0.);
            let mut menu = column()
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(180.))
                .p_2()
                .rounded(px(14.))
                .bg(rgb(surface))
                .shadow_lg();
            for (icon, label, op) in [
                (14, "播放", Op::Play),
                (44, "下一首播放", Op::Next),
                (22, "添加到队尾", Op::Append),
                (4, "下载", Op::Download),
                (26, "移除", Op::Remove),
            ] {
                if matches!(op, Op::Download)
                    && matches!(
                        track.source,
                        neri_model::TrackSource::Local | neri_model::TrackSource::Qq
                    )
                {
                    continue;
                }
                menu = menu.child(
                    row()
                        .px_2()
                        .h(px(36.))
                        .rounded_lg()
                        .cursor_pointer()
                        .when(matches!(op, Op::Remove), |d| d.text_color(rgb(0xe75156)))
                        .hover(|d| d.bg(rgba(0x88889924)))
                        .child(symbol(icon, 18.))
                        .child(label)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| {
                                cx.stop_propagation();
                                p.queue_op(index, op, cx);
                            }),
                        ),
                );
            }
            let dismiss =
                |p: &mut Player, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Player>| {
                    cx.stop_propagation();
                    p.shell.as_mut().unwrap().queue_panel.menu = None;
                    cx.notify();
                };
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .child(menu)
                    .on_mouse_down(MouseButton::Left, cx.listener(dismiss))
                    .on_mouse_down(MouseButton::Right, cx.listener(dismiss)),
            );
        }
        Some(root.into_any_element())
    }
}
