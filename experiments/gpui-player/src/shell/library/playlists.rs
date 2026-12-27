use super::super::Action::Catalog as Do;
use super::*;
use std::time::Instant;
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(super) struct ListUi {
    editing: bool,
    marked: HashSet<usize>,
    hover: Option<usize>,
    fades: std::collections::HashMap<usize, chrome::Transition>,
    landing: Option<(usize, usize, Instant)>,
    drag: Rc<Cell<Option<usize>>>,
    shifts: std::collections::HashMap<usize, chrome::Transition>,
}

#[derive(Clone)]
struct Handle(usize, String);
struct Glass {
    title: String,
    subtitle: String,
    cover: Option<ImageSource>,
    light: bool,
    bounds: Bounds<Pixels>,
    grab: Point<Pixels>,
    index: usize,
    count: usize,
    marked: bool,
    start: Instant,
    captured: bool,
}

impl Render for Glass {
    fn render(&mut self, win: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let mouse = win.mouse_position();
        if !self.captured
            && mouse.y > self.bounds.origin.y + px(150.)
            && std::env::var_os("NERI_DRAG_TEST").is_some()
        {
            self.captured = true;
            gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
            println!("PASS drag backdrop ready on third row");
        }
        let t = (self.start.elapsed().as_secs_f32() / 0.17).min(1.);
        if t < 1. {
            win.request_animation_frame();
        }
        let grow = self.bounds.size.width * (0.006 * chrome::ease(t, [0.2, 0., 0., 1.]));
        let x = self.bounds.origin.x - grow;
        let y = mouse.y - self.grab.y - px(18.);
        let shadow = |dy, blur, color| BoxShadow {
            inset: false,
            color: rgba(color).into(),
            offset: point(px(0.), px(dy)),
            blur_radius: px(blur),
            spread_radius: px(0.),
        };
        let tint = if self.light { 0xffffff00 } else { 0x25222e00 };
        let mut layers = div()
            .relative()
            .left(x - mouse.x + self.grab.x)
            .top(px(-18.))
            .w(self.bounds.size.width + grow * 2.)
            .h(px(68.));
        {
            // Only soften rows that intersect the floating card. Keep the
            // three-pixel insertion indicator outside the sample region.
            let row_offset = f32::from(y - self.bounds.origin.y) / 68.;
            let start = row_offset.floor() as i32;
            for delta in start..=start + 1 {
                let index = self.index as i32 + delta;
                if delta == 0 || index < 0 || index >= self.count as i32 {
                    continue;
                }
                let top = self.bounds.origin.y + px(delta as f32 * 68. + 3.);
                let overlap = (1. - (delta as f32 - row_offset).abs()).clamp(0., 1.);
                layers = layers.child(
                    div()
                        .absolute()
                        .left(grow)
                        .top(top - y)
                        .w(self.bounds.size.width)
                        .h(px(62.))
                        .overflow_hidden()
                        .rounded_xl()
                        .opacity((overlap * 5.).min(1.))
                        .child(crate::backdrop(0x00000001, 12., 2.8, 1.)),
                );
            }
        }
        layers.child(
            row()
                .size_full()
                .px(px(12.) + grow)
                .gap(px(14.))
                .rounded_xl()
                .shadow(vec![
                    shadow(18., 38., 0x0000002e),
                    shadow(4., 10., 0x9677ff1a),
                ])
                .overflow_hidden()
                .opacity(0.96)
                .child(crate::backdrop(tint | 87, 12., 28., 1.42))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_xl()
                        .border_1()
                        .border_color(rgba(0xffffff50)),
                )
                .text_color(rgb(if self.light { 0x25222e } else { 0xffffff }))
                .child(div().w(px(22.)).child(if self.marked { "✓" } else { "○" }))
                .child(
                    div()
                        .size(px(48.))
                        .rounded_xl()
                        .bg(rgba(0x968ac729))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(symbol(5, 22.))
                        .when_some(self.cover.clone(), |d, path| {
                            d.child(
                                img(path)
                                    .absolute()
                                    .inset_0()
                                    .size_full()
                                    .rounded_xl()
                                    .object_fit(ObjectFit::Cover),
                            )
                        }),
                )
                .child(
                    column()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.))
                                .child(self.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .opacity(0.68)
                                .child(self.subtitle.clone()),
                        ),
                )
                .child(div().w(px(32.)).child(symbol(34, 22.))),
        )
    }
}
impl Shell {
    fn playlist_matches(&self) -> Option<Vec<usize>> {
        if self.field.kind != Some(Kind::PlaylistFilter) {
            return None;
        }
        let query = self.field.value.trim().to_lowercase();
        if query.is_empty() {
            return None;
        }
        Some(
            self.state
                .lists
                .iter()
                .enumerate()
                .filter_map(|(i, (name, _))| {
                    let name = name.to_lowercase();
                    query
                        .split_whitespace()
                        .all(|w| name.contains(w))
                        .then_some(i)
                })
                .collect(),
        )
    }
    pub(in crate::shell) fn reset_lists(&mut self) {
        self.catalog.lists = ListUi::default();
    }
    pub(super) fn manage_lists(&mut self, op: Op) {
        if self.page != Page::Lists || self.selected.is_some() || self.adding.is_some() {
            return;
        }
        let n = self.state.lists.len();
        let matches = (op == Op::MarkAll)
            .then(|| self.playlist_matches())
            .flatten();
        let ui = &mut self.catalog.lists;
        match op {
            Op::ManageLists => {
                ui.editing = !ui.editing;
                ui.marked.clear();
                if self.field.kind != Some(Kind::PlaylistFilter) {
                    self.field = Default::default();
                }
            }
            Op::MarkList(i) if ui.editing && i < n => {
                if !ui.marked.insert(i) {
                    ui.marked.remove(&i);
                }
            }
            Op::MarkAll if ui.editing => {
                if let Some(indices) = matches {
                    if indices.iter().all(|i| ui.marked.contains(i)) {
                        for i in indices {
                            ui.marked.remove(&i);
                        }
                    } else {
                        ui.marked.extend(indices)
                    }
                } else if ui.marked.len() == n {
                    ui.marked.clear()
                } else {
                    ui.marked.extend(0..n)
                }
            }
            Op::RemoveMarked if ui.editing => {
                let mut i = 0;
                self.state.lists.retain(|_| {
                    let keep = !ui.marked.contains(&i);
                    i += 1;
                    keep
                });
                self.reset_lists();
                self.save();
            }
            _ => {}
        }
    }
    fn drop_list(&mut self, Handle(from, name): &Handle, to: usize) {
        let from = *from;
        let ui = &mut self.catalog.lists;
        let lists = &mut self.state.lists;
        if self.page != Page::Lists
            || self.selected.is_some()
            || !ui.editing
            || to >= lists.len()
            || from == to
            || lists.get(from).is_none_or(|v| v.0 != *name)
        {
            return;
        }
        let item = lists.remove(from);
        lists.insert(to, item);
        ui.marked = ui
            .marked
            .drain()
            .map(|i| {
                if i == from {
                    to
                } else if from < i && i <= to {
                    i - 1
                } else if to <= i && i < from {
                    i + 1
                } else {
                    i
                }
            })
            .collect();
        ui.landing = Some((from, to, Instant::now()));
        self.catalog.pending = None;
        self.save();
    }
    pub(in crate::shell) fn playlist_view(&self, cx: &mut Context<Player>) -> Div {
        let ui = &self.catalog.lists;
        let count = self.state.lists.len();
        let matches = self.playlist_matches();
        let shown = matches.as_ref().map_or(count, Vec::len);
        let all = shown > 0
            && matches.as_ref().map_or(ui.marked.len() == count, |v| {
                v.iter().all(|i| ui.marked.contains(i))
            });
        let accent = self.state.accent();
        let mut view = column().flex_1().min_h_0();
        if !ui.editing {
            view = view.child(
                row()
                    .flex_none()
                    .h(px(52.))
                    .px_3()
                    .border_b_1()
                    .border_color(rgba(0x88888836))
                    .child(
                        row()
                            .flex_1()
                            .h_full()
                            .cursor_pointer()
                            .text_color(rgb(accent))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(symbol(24, 20.))
                            .child("新建歌单")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|p, _, _, cx| p.act(Edit(Kind::Create), cx)),
                            ),
                    )
                    .child(button("导入 M3U", false, M3u(false), cx))
                    .when(count > 0 && self.adding.is_none(), |d| {
                        d.child(button("多选", false, Do(Op::ManageLists), cx))
                    }),
            );
        }
        if shown == 0 && matches.is_some() {
            view = view.child(
                div()
                    .p_4()
                    .text_center()
                    .opacity(0.7)
                    .child("未找到匹配的歌单"),
            );
        }
        view = view.child(
            uniform_list(
                "local-playlists",
                shown,
                cx.processor(move |p, range: std::ops::Range<usize>, win, cx| {
                    let s = p.shell.as_mut().unwrap();
                    let test = s.smoke && p.phase == 16 && win.is_window_active();
                    let ui = &mut s.catalog.lists;
                    if !cx.has_active_drag() {
                        ui.drag.set(None);
                    }
                    range
                        .map(|i| {
                            let i = matches.as_ref().map_or(i, |indices| indices[i]);
                            let (name, urls) = &s.state.lists[i];
                            let art = s.playlist_covers.get(name).map(String::as_str);
                            let (thumbnail, cover): (Div, Option<ImageSource>) = match art {
                                Some(url)
                                    if url.starts_with("https://")
                                        || url.starts_with("http://") =>
                                {
                                    (
                                        s.cloud.library_cover(url, cx),
                                        s.cloud.cached_thumbnail(url).map(Into::into),
                                    )
                                }
                                path => {
                                    (local_art(path, 48.), path.map(|p| PathBuf::from(p).into()))
                                }
                            };
                            let marked = ui.marked.contains(&i);
                            let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
                            let measured = bounds.clone();
                            let drag = ui.drag.clone();
                            let light = s.state.light;
                            let subtitle = format!("{} 首歌曲", urls.len());
                            let hover = ui.fades.entry(i).or_default().sample(
                                ui.hover == Some(i),
                                180.,
                                [0.2, 0., 0., 1.],
                                win,
                            );
                            let mut shift = 0.;
                            let mut landing = 0.;
                            if let Some((from, to, start)) = ui.landing {
                                let ms = start.elapsed().as_secs_f32() * 1000.;
                                if ms < 320. {
                                    win.request_animation_frame();
                                    if i == to {
                                        landing = 1. - chrome::ease(ms / 320., [0.2, 0., 0., 1.]);
                                    } else if (from.min(to)..=from.max(to)).contains(&i) {
                                        shift = if from < to { 68. } else { -68. }
                                            * (1.
                                                - chrome::ease(
                                                    (ms / 300.).min(1.),
                                                    [0.2, 0., 0., 1.],
                                                ));
                                    }
                                }
                            }
                            if let Some(from) = drag.get() {
                                let b = ui.shifts.entry(i).or_default();
                                let target = ui.hover == Some(i) && i != from;
                                shift += b.sample(target, 170., [0.2, 0., 0., 1.], win)
                                    * if from < i { -5. } else { 5. };
                            }
                            let mut item = row()
                                .w_full()
                                .relative()
                                .top(px(shift))
                                .h(px(68.))
                                .px_3()
                                .gap(px(14.))
                                .rounded_xl()
                                .bg(rgba(if marked {
                                    (accent << 8) | 31
                                } else {
                                    0x99999900 | ((hover * 22. + landing * 54.) as u32)
                                }))
                                .id(("playlist", i))
                                .when(drag.get() == Some(i), |d| d.opacity(0.))
                                .child(
                                    canvas(
                                        |_, _, _| (),
                                        move |b: Bounds<Pixels>, _, _, _| {
                                            measured.set(b);
                                            if test && i == 0 {
                                                println!(
                                                    "DRAG_READY {} {}",
                                                    f32::from(b.origin.x + b.size.width - px(28.)),
                                                    f32::from(b.origin.y + px(34.))
                                                );
                                            }
                                        },
                                    )
                                    .absolute()
                                    .inset_0()
                                    .size_full(),
                                )
                                .cursor_pointer()
                                .on_hover(cx.listener(move |p, h: &bool, _, cx| {
                                    let u = &mut p.shell.as_mut().unwrap().catalog.lists;
                                    if *h {
                                        u.hover = Some(i)
                                    } else if u.hover == Some(i) {
                                        u.hover = None
                                    }
                                    cx.notify();
                                }))
                                .on_click(cx.listener(move |p, _, _, cx| {
                                    let edit = p.shell.as_ref().unwrap().catalog.lists.editing;
                                    p.act(if edit { Do(Op::MarkList(i)) } else { Select(i) }, cx)
                                }))
                                .when(ui.editing, |d| {
                                    d.child(
                                        div()
                                            .w(px(22.))
                                            .text_size(px(21.))
                                            .text_color(rgb(accent))
                                            .child(if marked { "✓" } else { "○" }),
                                    )
                                })
                                .child(thumbnail)
                                .child(
                                    column()
                                        .gap(px(2.))
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(name.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .opacity(0.68)
                                                .child(format!("{} 首歌曲", urls.len())),
                                        ),
                                );
                            if ui.editing && matches.is_none() {
                                item = item
                                    .drag_over::<Handle>(move |d, h, _, _| {
                                        if h.0 == i {
                                            return d;
                                        }
                                        let d = d.border_color(rgb(accent)).opacity(0.72);
                                        if h.0 < i {
                                            d.border_b(px(3.))
                                        } else {
                                            d.border_t(px(3.))
                                        }
                                    })
                                    .on_drop(cx.listener(move |p, h: &Handle, _, cx| {
                                        p.shell.as_mut().unwrap().drop_list(h, i);
                                        cx.notify()
                                    }))
                                    .child(
                                        div()
                                            .id(("playlist-grab", i))
                                            .size(px(32.))
                                            .rounded_full()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_grab()
                                            .on_hover(move |over, _, _| {
                                                if test && i == 0 && *over {
                                                    println!("DRAG_HOVER");
                                                }
                                            })
                                            .hover(|d| d.bg(rgba(0x88888838)))
                                            .child(symbol(34, 22.))
                                            .on_click(|_, _, cx| cx.stop_propagation())
                                            .on_drag(
                                                Handle(i, name.clone()),
                                                move |h, grab, _, cx| {
                                                    drag.set(Some(i));
                                                    cx.new(|_: &mut Context<Glass>| Glass {
                                                        index: i,
                                                        count,
                                                        marked,
                                                        title: h.1.clone(),
                                                        subtitle: subtitle.clone(),
                                                        cover: cover.clone(),
                                                        light,
                                                        bounds: bounds.get(),
                                                        grab,
                                                        start: Instant::now(),
                                                        captured: false,
                                                    })
                                                },
                                            ),
                                    );
                            } else if !ui.editing {
                                item = item.child(symbol(41, 20.).opacity(0.6));
                            }
                            item
                        })
                        .collect()
                }),
            )
            .flex_1()
            .min_h_0(),
        );
        if ui.editing {
            view = view.child(
                row()
                    .flex_none()
                    .rounded_xl()
                    .bg(rgba(0x9286bb27))
                    .p_3()
                    .text_size(px(13.))
                    .child(format!("已选择 {} 个歌单", ui.marked.len()))
                    .child(button(
                        if all { "取消全选" } else { "全选" },
                        false,
                        Do(Op::MarkAll),
                        cx,
                    ))
                    .child(div().flex_1())
                    .when(!ui.marked.is_empty(), |d| {
                        d.child(self.confirm_button(Op::RemoveMarked, "删除", cx))
                    })
                    .child(button("完成", true, Do(Op::ManageLists), cx)),
            );
        }
        view
    }
}
impl Player {
    pub(in crate::shell) fn verify_playlists(&mut self, cx: &mut Context<Self>) {
        self.act(Go(Page::Lists), cx);
        let s = self.shell.as_mut().unwrap();
        let urls: Vec<_> = s
            .tracks
            .iter()
            .filter(|t| t.source == neri_model::TrackSource::Local)
            .map(|t| t.url.clone())
            .collect();
        s.state.lists = vec![
            ("清晨漫步".into(), urls.clone()),
            ("公路旅行".into(), vec![urls[1].clone()]),
            ("深夜电台".into(), vec![]),
        ];
        self.act(Do(Op::ManageLists), cx);
        self.act(Do(Op::MarkList(0)), cx);
        let s = self.shell.as_mut().unwrap();
        let handle = Handle(0, "清晨漫步".into());
        s.drop_list(&handle, 2);
        s.drop_list(&handle, 1);
        assert_eq!(s.catalog.lists.marked, HashSet::from([2]));
        assert_eq!(s.state.lists[0].0, "公路旅行");
        s.drop_list(&Handle(2, "清晨漫步".into()), 1);
        assert_eq!(s.catalog.lists.marked, HashSet::from([1]));
        self.act(Do(Op::RemoveMarked), cx);
        assert_eq!(self.shell.as_ref().unwrap().state.lists.len(), 3);
        self.act(Do(Op::ManageLists), cx);
        self.act(Select(1), cx);
        assert_eq!(self.item(0).unwrap().url, urls[0]);
        assert_eq!(self.shell.as_ref().unwrap().visible.len(), urls.len());
        self.act(Go(Page::Lists), cx);
        self.act(Do(Op::ManageLists), cx);
        self.act(Do(Op::MarkList(1)), cx);
        println!(
            "PASS playlist reorder down/up, stale drop, selection identity, delete guard, detail and back"
        );
    }
}
