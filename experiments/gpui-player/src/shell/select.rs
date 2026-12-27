//! Settings selector. Render at the window root so a scrolling card cannot clip it.
use super::*;
use std::{cell::Cell, rc::Rc, time::Instant};

pub(super) struct Menu {
    bounds: Bounds<Pixels>,
    options: Vec<(SharedString, Action)>,
    selected: usize,
    active: usize,
    scroll: ScrollHandle,
    opened: Instant,
    closing: Option<Instant>,
}
const EASE: [f32; 4] = [0.25, 0.1, 0.25, 1.];

impl Menu {
    fn progress(&self, seconds: f32, exit: f32) -> f32 {
        if let Some(end) = self.closing {
            chrome::ease((end - self.opened).as_secs_f32() / seconds, EASE)
                * (1. - chrome::ease(end.elapsed().as_secs_f32() / exit, EASE))
        } else {
            chrome::ease(self.opened.elapsed().as_secs_f32() / seconds, EASE)
        }
    }
    pub(super) fn finished(&self) -> bool {
        self.closing
            .is_some_and(|end| end.elapsed().as_secs_f32() >= 0.2)
    }
}

pub(super) fn trigger(
    labels: impl IntoIterator<Item = impl Into<SharedString>>,
    selected: usize,
    action: impl Fn(usize) -> Action,
    cx: &Context<Player>,
) -> Div {
    let options: Vec<_> = labels
        .into_iter()
        .enumerate()
        .map(|(i, name)| (preferences::tr(name), action(i)))
        .collect();
    let Some((label, _)) = options.get(selected) else {
        return div();
    };
    let bounds = Rc::new(Cell::new(Bounds::default()));
    let measured = bounds.clone();
    let player = cx.entity();
    row()
        .relative()
        .gap_1()
        .h(px(34.))
        .pl(px(14.))
        .pr(px(10.))
        .rounded_lg()
        .text_size(px(13.))
        .cursor_pointer()
        .bg(rgba(0x92929e12))
        .hover(|d| d.bg(rgba(0x92929e28)))
        .child(label.clone())
        .child(
            canvas(
                |_, _, _| (),
                move |b: Bounds<Pixels>, _, win, cx| {
                    let s = player.read(cx).shell.as_ref().unwrap();
                    let center = b.center();
                    let t = s
                        .select
                        .as_ref()
                        .filter(|menu| menu.bounds.contains(&center))
                        .map_or(0., |menu| menu.progress(0.2, 0.2));
                    let (sin, cos) = (t * std::f32::consts::PI).sin_cos();
                    let pos = |x: f32, y: f32| {
                        point(
                            center.x + px(x * cos - y * sin),
                            center.y + px(x * sin + y * cos),
                        )
                    };
                    let mut path = PathBuilder::stroke(px(1.6));
                    path.move_to(pos(-4., -2.));
                    path.line_to(pos(0., 2.));
                    path.line_to(pos(4., -2.));
                    win.visual_path(&mut path);
                    if let Ok(p) = path.build() {
                        win.paint_path(
                            p,
                            rgba(if s.state.light {
                                0x21212899
                            } else {
                                0xffffff99
                            }),
                        )
                    }
                },
            )
            .size(px(16.)),
        )
        .child(
            canvas(|_, _, _| (), move |b, _, _, _| measured.set(b))
                .absolute()
                .inset_0()
                .size_full(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |p, _, w, cx| {
                cx.stop_propagation();
                let s = p.shell.as_mut().unwrap();
                w.focus(&s.focus, cx);
                let scroll = ScrollHandle::new();
                scroll.scroll_to_item(selected);
                s.select = Some(Menu {
                    bounds: bounds.get(),
                    options: options.clone(),
                    selected,
                    active: selected,
                    scroll,
                    opened: Instant::now(),
                    closing: None,
                });
                cx.notify()
            }),
        )
}

impl Player {
    fn choose_option(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        if let Some(menu) = self.shell.as_mut().unwrap().select.as_mut() {
            if menu.closing.is_some() {
                return;
            }
            menu.closing = Some(Instant::now());
            if let Some(i) = index
                && i != menu.selected
            {
                let action = menu.options[i].1;
                self.act(action, cx)
            }
        }
        cx.notify()
    }
    pub(super) fn select_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(m) = self.shell.as_mut().unwrap().select.as_mut() else {
            return false;
        };
        if m.closing.is_some() {
            return false;
        }
        cx.stop_propagation();
        let n = m.options.len();
        let active = m.active;
        match key {
            "up" => m.active = (active + n - 1) % n,
            "down" => m.active = (active + 1) % n,
            "home" => m.active = 0,
            "end" => m.active = n - 1,
            "enter" | "space" => {
                self.choose_option(Some(active), cx);
                return true;
            }
            "escape" | "tab" => {
                self.choose_option(None, cx);
                return true;
            }
            _ => return true,
        }
        m.scroll.scroll_to_item(m.active);
        cx.notify();
        true
    }
}
impl Menu {
    pub(super) fn view(&self, win: &mut Window, s: &Shell, cx: &Context<Player>) -> Div {
        let size = win.viewport_size();
        let width = f32::from(self.bounds.size.width)
            .max(200.)
            .min((f32::from(size.width) - 16.).max(0.));
        let left = f32::from(self.bounds.origin.x)
            .min(f32::from(size.width) - 8. - width)
            .max(8.);
        let top = f32::from(self.bounds.origin.y);
        let bottom = top + f32::from(self.bounds.size.height);
        let below = f32::from(size.height) - bottom - 12.;
        let above = top - 12.;
        let up = below < (self.options.len() as f32 * 34. + 10.).min(280.) && above > below;
        let h = (self.options.len() as f32 * 34. + 10.)
            .min(280.)
            .min(if up { above } else { below })
            .max(0.);
        let y = if up { top - h - 4. } else { bottom + 4. };
        let accent = s.state.accent();
        let t = self.progress(0.12, 0.08);
        if self.opened.elapsed().as_secs_f32() < 0.2 || self.closing.is_some() {
            win.request_animation_frame()
        }
        if self.closing.is_some() && t <= 0. {
            return div().absolute();
        }
        let list = column()
            .id("settings-select-options")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(self.options.iter().enumerate().map(|(i, (label, _))| {
                row()
                    .h(px(34.))
                    .flex_none()
                    .px_3()
                    .rounded_lg()
                    .cursor_pointer()
                    .when(i == self.selected, |d| {
                        d.text_color(rgb(accent)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(i == self.active, |d| d.bg(rgba(accent << 8 | 0x18)))
                    .hover(|d| d.bg(rgba(0x90909c25)))
                    .child(div().flex_1().truncate().child(label.clone()))
                    .when(i == self.selected, |d| d.child("✓"))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| {
                            cx.stop_propagation();
                            p.choose_option(Some(i), cx)
                        }),
                    )
            }));
        let panel = div()
            .absolute()
            .left(px(left))
            .top(px(y))
            .w(px(width))
            .h(px(h))
            .p(px(5.))
            .rounded_xl()
            .text_size(px(13.))
            .shadow_lg()
            .overflow_hidden()
            .opacity(t)
            .bg(rgb(s.state.card()))
            .child(list);
        div()
            .absolute()
            .inset_0()
            .size_full()
            .occlude()
            .on_any_mouse_down(cx.listener(|p, _, _, cx| {
                cx.stop_propagation();
                p.choose_option(None, cx)
            }))
            .child(panel)
    }
}
