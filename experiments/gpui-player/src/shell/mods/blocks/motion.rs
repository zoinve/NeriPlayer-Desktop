use super::*;
use std::time::Instant;

#[derive(Default)]
pub(super) struct State {
    gradients: HashMap<(Vec<u32>, u32, u32), Arc<RenderImage>>,
    transitions: HashMap<String, Tween>,
    drag: Option<(usize, Point<Pixels>, f32)>,
    menu: Option<(usize, Point<Pixels>)>,
    pub(super) intermediate: bool,
}
struct Tween {
    from: [f32; 10],
    to: [f32; 10],
    start: Instant,
}
impl Tween {
    fn sample(&self) -> [f32; 10] {
        let t = self.start.elapsed().as_secs_f32() / 0.32;
        if t >= 1. {
            return self.to;
        }
        // ease-standard: cubic-bezier(.2,0,0,1)
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..14 {
            let u = (lo + hi) * 0.5;
            if 0.6 * u * (1. - u) * (1. - u) + u * u * u < t {
                lo = u
            } else {
                hi = u
            }
        }
        let y = lo * lo * (3. - 2. * lo);
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * y)
    }
}
impl State {
    pub(super) fn tick(&mut self) -> bool {
        let mut active = false;
        for t in self.transitions.values_mut() {
            if t.from != t.to {
                active = true;
                if t.start.elapsed() >= Duration::from_millis(320) {
                    t.from = t.to
                }
            }
        }
        active
    }
}
fn probe(d: Div, name: &'static str) -> Div {
    d.relative().child(
        canvas(
            |_, _, _| (),
            move |b: Bounds<Pixels>, _, _, _| {
                if name == "pin" && std::env::var_os("NERI_MENU_FRAME").is_some() {
                    gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed)
                }
                println!(
                    "FORM_READY {name} {} {}",
                    f32::from(b.center().x),
                    f32::from(b.center().y)
                )
            },
        )
        .absolute()
        .inset_0()
        .size_full(),
    )
}
impl Tree {
    pub(in crate::shell::mods) fn dismiss_menu(&self) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|v| v.motion.borrow_mut().menu.take().is_some())
    }
}
impl View {
    // GPUI's quad shader takes two stops. Cache the projected colour ramp for longer gradients.
    pub(super) fn gradient(self: &Rc<Self>, d: Div, s: &Value, accent: u32) -> Div {
        let g = &s["gradient"];
        let Some(colors) = g
            .as_array()
            .or_else(|| g["colors"].as_array())
            .filter(|a| a.len() > 2)
        else {
            return d;
        };
        let stops: Vec<_> = colors
            .iter()
            .take(6)
            .filter_map(Value::as_str)
            .map(|c| color(c, accent))
            .collect();
        if stops.len() < 2 {
            return d;
        }
        let angle = g["angle"].as_f64().unwrap_or(90.).rem_euclid(360.) as f32;
        let corner = if s["corner"] == "full" {
            999.
        } else {
            num(&s["corner"], 0., 500.)
        };
        let weak = Rc::downgrade(self);
        d.child(
            canvas(
                |_, _, _| (),
                move |bounds: Bounds<Pixels>, _, win, _| {
                    let Some(view) = weak.upgrade() else { return };
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    if w <= 0. || h <= 0. {
                        return;
                    }
                    let ratio = (w / h * 64.).round().clamp(1., 8192.) as u32;
                    let mut state = view.motion.borrow_mut();
                    let key = (stops, angle.to_bits(), ratio);
                    if state.gradients.len() >= 32 && !state.gradients.contains_key(&key) {
                        state.gradients.clear()
                    }
                    let image = state
                        .gradients
                        .entry(key)
                        .or_insert_with_key(|(stops, _, _)| {
                            let (y, x) = angle.to_radians().sin_cos();
                            let x = x * ratio as f32 / 64.;
                            let span = x.abs() + y.abs();
                            crate::controls::texture(image::RgbaImage::from_fn(256, 128, |u, v| {
                                let t = (0.5
                                    + ((u as f32 / 255. - 0.5) * x + (v as f32 / 127. - 0.5) * y)
                                        / span)
                                    .clamp(0., 1.)
                                    * (stops.len() - 1) as f32;
                                let i = (t as usize).min(stops.len() - 2);
                                let a = stops[i].to_be_bytes();
                                let b = stops[i + 1].to_be_bytes();
                                image::Rgba(std::array::from_fn(|j| {
                                    (a[j] as f32 + (b[j] as f32 - a[j] as f32) * (t - i as f32))
                                        .round() as u8
                                }))
                            }))
                        })
                        .clone();
                    let _ = win.paint_image(
                        bounds,
                        bounds,
                        Corners::all(px(corner.min(w.min(h) * 0.5))),
                        image,
                        0,
                        false,
                    );
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
    }
    pub(super) fn transform(&self, mut d: Div, b: &Value, accent: u32) -> Div {
        let s = &b["style"];
        if !s.is_object() {
            return d;
        }
        let ink = s["color"]
            .as_str()
            .map_or(0, |c| color(c, accent))
            .to_be_bytes();
        let offset = |i: usize| s["offset"][i].as_f64().unwrap_or(0.).clamp(-1600., 1600.) as f32;
        let target = [
            num(&s["scale"], 1., 4.),
            offset(0),
            offset(1),
            if s["corner"] == "full" {
                999.
            } else {
                num(&s["corner"], 0., 500.)
            },
            num(&s["alpha"], num(&s["opacity"], 1., 1.), 1.),
            ink[0] as f32,
            ink[1] as f32,
            ink[2] as f32,
            ink[3] as f32,
            s["rotate"].as_f64().unwrap_or(0.).clamp(-3600., 3600.) as f32,
        ];
        let mut v = target;
        if b["animate"] == true
            && let Some(id) = b["id"].as_str()
        {
            let mut state = self.motion.borrow_mut();
            if state.transitions.len() < 500 || state.transitions.contains_key(id) {
                let t = state
                    .transitions
                    .entry(id.to_string())
                    .or_insert_with(|| Tween {
                        from: target,
                        to: target,
                        start: Instant::now(),
                    });
                if t.to != target {
                    *t = Tween {
                        from: t.sample(),
                        to: target,
                        start: Instant::now(),
                    }
                }
                v = t.sample();
                if v != t.from && v != t.to {
                    state.intermediate = true
                }
            }
        }
        if v[8] > 0. && s["gradient"].is_null() {
            d = d.bg(rgba(u32::from_be_bytes(std::array::from_fn(|i| {
                v[i + 5].round() as u8
            }))))
        }
        if s.get("corner").is_some() {
            d = d.rounded(px(v[3]))
        }
        if v[0] != 1. || v[1] != 0. || v[2] != 0. || v[9] != 0. {
            d = d.visual_pose([v[1], v[2], v[9], v[0]])
        }
        d.opacity(v[4])
    }
    pub(super) fn swipe(
        self: &Rc<Self>,
        mut line: Div,
        item: &Value,
        key: usize,
        accent: u32,
        cx: &Context<Player>,
    ) -> Div {
        let state = self.motion.borrow();
        let delta = state.drag.filter(|d| d.0 == key).map_or(0., |d| d.2);
        let menu = state.menu.filter(|m| m.0 == key);
        drop(state);
        let actions = [&item["swipe"]["start"], &item["swipe"]["end"]];
        let options = item["menu"]
            .as_array()
            .into_iter()
            .flatten()
            .take(24)
            .chain(actions)
            .filter_map(|a| Some((a, a["onClick"]["@"].as_u64()?)));
        if options.clone().next().is_none() {
            return self.clickable(line, item, cx);
        }
        let runs = actions.map(|a| {
            a["onClick"]["@"]
                .as_u64()
                .filter(|_| a["enabled"] != false && a["disabled"] != true)
        });
        let click = item["onClick"]["@"]
            .as_u64()
            .filter(|_| item["enabled"] != false && item["disabled"] != true);
        let toggle = || {
            let weak = Rc::downgrade(self);
            cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if let Some(v) = weak.upgrade() {
                    v.motion.borrow_mut().menu = Some((key, e.position));
                    cx.notify()
                }
            })
        };
        let mut dots = div()
            .cursor_pointer()
            .px_3()
            .py_1()
            .rounded_full()
            .hover(|s| s.bg(rgba(0x99999933)))
            .child("•••")
            .on_mouse_down(MouseButton::Left, toggle());
        if self.probe.get() {
            dots = probe(dots, "dots")
        }
        line = line.child(dots).relative().left(px(delta));
        let weak = Rc::downgrade(self);
        let down = weak.clone();
        let up = weak.clone();
        let out = weak.clone();
        let mut holder = div().relative().overflow_hidden().rounded_lg();
        if delta != 0. {
            let i = usize::from(delta < 0.);
            holder = holder.child(
                row()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(delta.abs()))
                    .when(i == 1, |d| d.right_0())
                    .justify_center()
                    .overflow_hidden()
                    .bg(rgb(if i == 0 { accent } else { 0xc6414a }))
                    .text_color(rgb(0xffffff))
                    .child(text(actions[i], &["title"])),
            )
        }
        holder = holder
            .child(line)
            .on_mouse_down(MouseButton::Right, toggle())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(v) = down.upgrade() {
                        let mut s = v.motion.borrow_mut();
                        s.menu = None;
                        s.drag = Some((key, e.position, 0.));
                        cx.notify()
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
                if e.dragging()
                    && let Some(v) = weak.upgrade()
                    && let Some((_, origin, x)) =
                        v.motion.borrow_mut().drag.as_mut().filter(|d| d.0 == key)
                {
                    let dx = f32::from(e.position.x - origin.x);
                    let dy = f32::from(e.position.y - origin.y);
                    *x = if dx.abs() > dy.abs() && runs[usize::from(dx < 0.)].is_some() {
                        dx.clamp(-112., 112.)
                    } else {
                        0.
                    };
                    cx.notify()
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |_, _, _, cx| {
                    if let Some(v) = out.upgrade()
                        && v.motion.borrow().drag.is_some_and(|d| d.0 == key)
                    {
                        v.motion.borrow_mut().drag = None;
                        cx.notify()
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |_, e: &MouseUpEvent, _, cx| {
                    if let Some(v) = up.upgrade() {
                        let drag = v.motion.borrow_mut().drag.take();
                        if let Some((_, start, x)) = drag.filter(|d| d.0 == key) {
                            let tap = f32::from(e.position.x - start.x).abs() < 5.
                                && f32::from(e.position.y - start.y).abs() < 5.;
                            if let Some(run) = if tap {
                                click
                            } else if x.abs() >= 64. {
                                runs[usize::from(x < 0.)]
                            } else {
                                None
                            } {
                                v.run(run, false, None)
                            }
                            cx.notify()
                        }
                    }
                }),
            );
        if self.probe.get() {
            holder = probe(holder, "swipe")
        }
        let mut result = column().child(holder);
        if let Some((_, pos)) = menu {
            let light = appearance::button_colors(cx).1 == 0xffffff;
            let weak = Rc::downgrade(self);
            let mut choices = column()
                .w(px(212.))
                .p(px(5.))
                .rounded(px(14.))
                .shadow_lg()
                .occlude()
                .bg(rgb(if light { 0xfffbff } else { 0x302e38 }))
                .text_size(px(14.))
                .on_mouse_down_out(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(v) = weak.upgrade() {
                        v.motion.borrow_mut().menu = None;
                        cx.notify()
                    }
                }));
            for (a, run) in options {
                let enabled = a["enabled"] != false
                    && a["disabled"] != true
                    && !self
                        .batches
                        .borrow()
                        .get(&run)
                        .is_some_and(|b| b.pending.is_some());
                let weak = Rc::downgrade(self);
                let mut btn = row()
                    .gap(px(10.))
                    .rounded(px(8.))
                    .px(px(10.))
                    .h(px(34.))
                    .flex_none()
                    .when(enabled, |d| {
                        d.cursor_pointer().hover(|s| s.bg(rgba(0x99999930)))
                    })
                    .when(!enabled, |d| d.opacity(0.38))
                    .when(a["style"] == "danger", |d| d.text_color(rgb(0xe45055)))
                    .child(div().truncate().child(text(a, &["title"])))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            if enabled && let Some(v) = weak.upgrade() {
                                v.motion.borrow_mut().menu = None;
                                v.run(run, false, None);
                                cx.notify()
                            }
                        }),
                    );
                if self.probe.get() && a["title"] == "置顶" {
                    btn = probe(btn, "pin")
                }
                if self.probe.get() && !enabled {
                    btn = probe(btn, "disabled")
                }
                choices = choices.child(btn)
            }
            let popup = choices
                .id(("mod-actions", key))
                .max_h(px(360.))
                .overflow_y_scroll();
            result = result.child(
                deferred(
                    anchored()
                        .position(pos)
                        .snap_to_window_with_margin(px(8.))
                        .child(popup),
                )
                .priority(5),
            )
        }
        result
    }
}
