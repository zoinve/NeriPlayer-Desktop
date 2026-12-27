use super::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use tokio::sync::oneshot::{self, Receiver, error::TryRecvError};
mod chart;
mod motion;
mod pictures;

#[derive(Default, Clone)]
pub(super) struct Tree(Rc<RefCell<Option<Rc<View>>>>);
struct Batch {
    next: u64,
    rows: Vec<Value>,
    done: bool,
    pending: Option<Receiver<Result<Value, String>>>,
    error: Option<String>,
}
pub(super) struct View {
    service: Arc<Mods>,
    owner: String,
    view: u64,
    rev: u64,
    probe: std::cell::Cell<bool>,
    batches: RefCell<HashMap<u64, Batch>>,
    pictures: RefCell<pictures::Cache>,
    tabs: RefCell<HashMap<usize, usize>>,
    motion: RefCell<motion::State>,
}
pub(super) fn supported(b: &Value) -> bool {
    matches!(
        b["type"].as_str(),
        Some(
            "view"
                | "chart"
                | "grid"
                | "pager"
                | "list"
                | "covers"
                | "image"
                | "icon"
                | "button"
                | "buttons"
                | "text"
                | "heading"
                | "divider"
                | "songs"
        )
    )
}
fn find<'a>(
    items: &'a mut [Value],
    id: &str,
    depth: u8,
    budget: &mut usize,
) -> Option<&'a mut Value> {
    if depth > 10 {
        return None;
    }
    for b in items {
        if *budget == 0 {
            return None;
        }
        *budget -= 1;
        if b["id"] == id {
            return Some(b);
        }
        let key = match b["type"].as_str() {
            Some("view" | "grid") => "items",
            Some("pager") => "pages",
            _ if b["blocks"].is_array() => "blocks",
            _ => continue,
        };
        if let Some(items) = b.get_mut(key).and_then(Value::as_array_mut)
            && let Some(hit) = find(items, id, depth + 1, budget)
        {
            return Some(hit);
        }
    }
    None
}
impl Tree {
    pub(super) fn bind(
        &self,
        service: &Arc<Mods>,
        owner: &str,
        view: u64,
        rev: u64,
        probe: bool,
    ) -> Rc<View> {
        let mut slot = self.0.borrow_mut();
        if slot
            .as_ref()
            .is_none_or(|s| s.view != view || s.rev != rev || s.owner != owner)
        {
            *slot = Some(Rc::new(View {
                service: service.clone(),
                owner: owner.into(),
                view,
                rev,
                probe: std::cell::Cell::new(probe),
                batches: Default::default(),
                pictures: Default::default(),
                tabs: Default::default(),
                motion: Default::default(),
            }))
        }
        let view = slot.as_ref().unwrap();
        view.probe.set(probe);
        view.clone()
    }
    pub(super) fn update(&self, items: &mut [Value], change: &Value) {
        let Some(id) = change["id"].as_str() else {
            return;
        };
        let Some(b) = find(items, id, 0, &mut 1500) else {
            return;
        };
        let Some(fields) = change["change"].as_object() else {
            return;
        };
        if (fields.contains_key("items") || fields.contains_key("more"))
            && let Some(run) = b["more"]["@"].as_u64()
            && let Some(v) = self.0.borrow().as_ref()
        {
            v.batches.borrow_mut().remove(&run);
        }
        for (key, val) in fields {
            if key == "style"
                && let Some(style) = b["style"].as_object_mut()
                && let Some(patch) = val.as_object()
            {
                style.extend(patch.clone());
            } else if key != "type" && key != "id" {
                b[key] = val.clone()
            }
        }
    }
    pub(super) fn poll(&self) -> bool {
        let slot = self.0.borrow();
        let Some(view) = slot.as_ref() else {
            return false;
        };
        let mut changed = view.pictures.borrow_mut().poll() | view.motion.borrow_mut().tick();
        for batch in view.batches.borrow_mut().values_mut() {
            let Some(rx) = batch.pending.as_mut() else {
                continue;
            };
            let result = match rx.try_recv() {
                Ok(r) => r,
                Err(TryRecvError::Empty) => continue,
                Err(_) => Err("操作已结束".into()),
            };
            batch.pending = None;
            changed = true;
            match result {
                Ok(v) if v["items"].is_array() => {
                    let rows = v["items"].as_array().unwrap();
                    batch
                        .rows
                        .extend(rows.iter().take(500 - batch.rows.len()).cloned());
                    batch.done = rows.is_empty() || v["hasMore"] != true || batch.rows.len() >= 500;
                    batch.next += 1;
                }
                Ok(v) if v["gone"] == true => batch.error = Some("操作已失效，请刷新".into()),
                Ok(_) => {}
                Err(e) => batch.error = Some(e),
            }
        }
        changed
    }
    pub(super) fn animated(&self) -> bool {
        self.0.borrow().as_ref().is_some_and(|v| {
            let s = v.motion.borrow();
            s.intermediate
        })
    }
    pub(super) fn verified(&self) -> bool {
        self.0.borrow().as_ref().is_some_and(|v| {
            v.pictures.borrow().verified()
                && v.batches.borrow().values().any(|b| {
                    b.done && b.next == 4 && b.rows.len() == 2 && b.rows[1]["title"] == "夜色航线"
                })
        })
    }
}
fn num(v: &Value, default: f32, max: f32) -> f32 {
    v.as_f64().map_or(default, |v| (v as f32).clamp(0., max))
}
fn color(s: &str, accent: u32) -> u32 {
    let (name, alpha) = s.split_once('/').unwrap_or((s, "1"));
    let (ink, a) = match name {
        "surfaceContainer" | "surfaceContainerHigh" => (0x909098, 0.14),
        "primaryContainer" => (accent, 0.18),
        "tertiary" | "tertiaryContainer" => (
            appearance::mix(accent, 0xea6288, 0.72),
            if name.ends_with("Container") {
                0.24
            } else {
                1.
            },
        ),
        "secondary" | "secondaryContainer" => (
            appearance::mix(accent, 0x28bda3, 0.72),
            if name.ends_with("Container") {
                0.24
            } else {
                1.
            },
        ),
        "onPrimary" => (0xffffff, 1.),
        "outlineVariant" => (0x909098, 0.45),
        _ => (
            name.strip_prefix('#')
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .unwrap_or(accent),
            1.,
        ),
    };
    ink << 8 | (255. * a * alpha.parse::<f32>().unwrap_or(1.).clamp(0., 1.)) as u32
}
fn styled(mut d: Div, s: &Value, accent: u32) -> Div {
    let g = &s["gradient"];
    if let Some(stops) = g
        .as_array()
        .or_else(|| g["colors"].as_array())
        .filter(|a| a.len() == 2)
    {
        let stop = |i: usize, t| {
            linear_color_stop(
                rgba(color(stops[i].as_str().unwrap_or("primary"), accent)),
                t,
            )
        };
        d = d.bg(linear_gradient(
            (g["angle"].as_f64().unwrap_or(90.) + 90.).rem_euclid(360.) as f32,
            stop(0, 0.),
            stop(stops.len() - 1, 1.),
        ))
    }
    if s["width"] == "fill" {
        d = d.w_full()
    } else if s["width"].is_number() {
        d = d.w(px(num(&s["width"], 0., 1600.)))
    }
    if s["height"].is_number() {
        d = d.h(px(num(&s["height"], 0., 1600.)))
    }
    if s["weight"].as_f64().unwrap_or_default() > 0. {
        d = d.flex_1().min_w_0()
    }
    if s["align"] == "center" {
        d = d.items_center()
    } else if s["align"] == "end" {
        d = d.items_end()
    }
    if s["justify"] == "center" {
        d = d.justify_center()
    } else if s["justify"] == "end" {
        d = d.justify_end()
    } else if s["justify"] == "between" {
        d = d.justify_between()
    }
    if s["border"].is_object() {
        d = d
            .border(px(num(&s["border"]["width"], 1., 16.)))
            .border_color(rgba(color(
                s["border"]["color"].as_str().unwrap_or("outlineVariant"),
                accent,
            )))
    }
    let pad = &s["padding"];
    if pad.is_null() {
        return d;
    }
    let y = num(&pad[0], num(pad, 0., 200.), 200.);
    let x = num(&pad[1], y, 200.);
    d.pt(px(y))
        .pr(px(x))
        .pb(px(num(&pad[2], y, 200.)))
        .pl(px(num(&pad[3], x, 200.)))
}
impl View {
    fn run(&self, run: u64, more: bool, value: Option<Value>) {
        let mut batches = self.batches.borrow_mut();
        let batch = batches.entry(run).or_insert_with(|| Batch {
            next: 2,
            rows: vec![],
            pending: None,
            error: None,
            done: false,
        });
        if batch.pending.is_some() || batch.done {
            return;
        }
        let (tx, rx) = oneshot::channel();
        batch.pending = Some(rx);
        batch.error = None;
        let mut args = json!({"view":self.view,"revision":self.rev,"run":run});
        if more {
            args["page"] = json!(batch.next)
        }
        if let Some(value) = value {
            args["value"] = value
        }
        let owner = self.owner.clone();
        let service = self.service.clone();
        runtime().spawn(async move {
            if tx.is_closed() {
                return;
            }
            let input = neri_mod::json::json(&args);
            let res = if more {
                service
                    .call(&owner, "page.more", &input, Duration::from_secs(30), true)
                    .await
            } else {
                service.tapped(&owner, "page.run", &input).await
            };
            let _ = tx.send(
                res.map_err(|e| e.message)
                    .and_then(|v| serde_json::from_str(v.get()).map_err(|e| e.to_string())),
            );
        });
    }
    fn action(self: &Rc<Self>, mut d: Div, run: u64, more: bool, cx: &Context<Player>) -> Div {
        let weak = Rc::downgrade(self);
        if self.probe.get() {
            let name = if more {
                if self
                    .batches
                    .borrow()
                    .get(&run)
                    .is_some_and(|b| b.error.is_some())
                {
                    "retry".into()
                } else {
                    format!(
                        "more{}",
                        self.batches.borrow().get(&run).map_or(2, |b| b.next)
                    )
                }
            } else {
                "card".into()
            };
            d = d.relative().child(
                canvas(
                    |_, _, _| (),
                    move |b: Bounds<Pixels>, _, win, _| {
                        let pos = win.visual_point(b.origin + point(px(18.), px(14.)));
                        println!(
                            "FORM_READY {} {} {}",
                            name,
                            f32::from(pos.x),
                            f32::from(pos.y)
                        )
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
        }
        d.cursor_pointer()
            .hover(|s| s.bg(rgba(0x9999aa30)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(v) = weak.upgrade() {
                        v.run(run, more, None);
                        cx.notify()
                    }
                }),
            )
    }
    pub(super) fn render(
        self: &Rc<Self>,
        b: &Value,
        depth: u8,
        left: &mut usize,
        cx: &Context<Player>,
        field: &dyn Fn(&Value) -> Option<Div>,
    ) -> Div {
        if depth > 9 || *left == 0 {
            return div();
        }
        *left -= 1;
        if let Some(control) = field(b) {
            let accent = appearance::button_colors(cx).0;
            return self.transform(styled(control, &b["style"], accent), b, accent);
        }
        let index = *left;
        let accent = appearance::button_colors(cx).0;
        let s = &b["style"];
        let kind = b["type"].as_str().unwrap_or("");
        let mut d = column().flex_none().min_w_0();
        match kind {
            "chart" => d = chart::plot(b, accent, self.probe.get()),
            "view" | "grid" | "buttons" => {
                let layout = b["layout"].as_str().unwrap_or(if kind == "buttons" {
                    "flow"
                } else {
                    "column"
                });
                let grid = kind == "grid";
                let cols = num(&b["columns"], 0., 8.) as u16;
                let gap = if grid {
                    num(&b["gap"], 12., 200.)
                } else {
                    num(&s["gap"], 0., 200.)
                };
                d = if grid && cols > 0 {
                    div().grid().grid_cols(cols)
                } else if grid || layout == "flow" {
                    div().flex().flex_wrap()
                } else if layout == "row" {
                    div().flex()
                } else {
                    d
                };
                d = d.relative().gap(px(gap));
                d = self.gradient(d, s, accent);
                for (i, item) in b["items"].as_array().into_iter().flatten().enumerate() {
                    if *left == 0 {
                        break;
                    }
                    let mut child = self.render(item, depth + 1, left, cx, field);
                    if grid && cols == 0 {
                        child = child
                            .w(px(num(&b["minWidth"], 160., 1600.).max(48.)))
                            .flex_grow(1.)
                    }
                    if layout == "stack" && i > 0 {
                        child = child.absolute()
                    }
                    d = d.child(child)
                }
                if b["scroll"] == true {
                    d = div().child(d.id(("block-scroll", index)).overflow_x_scroll())
                }
            }
            "pager" => {
                if let Some(pages) = b["pages"].as_array() {
                    let picked = self
                        .tabs
                        .borrow()
                        .get(&index)
                        .copied()
                        .filter(|i| *i < pages.len())
                        .unwrap_or_else(|| {
                            pages
                                .iter()
                                .position(|p| p["id"] == b["value"])
                                .unwrap_or_default()
                        });
                    let mut tabs = row().flex_wrap();
                    for (i, page) in pages.iter().take(20).enumerate() {
                        let weak = Rc::downgrade(self);
                        let run = b["onChange"]["@"].as_u64();
                        let value = page["id"].clone();
                        tabs = tabs.child(
                            div()
                                .px_3()
                                .py_2()
                                .cursor_pointer()
                                .rounded_full()
                                .when(picked == i, |d| d.bg(rgba(accent << 8 | 40)))
                                .child(text(page, &["title"]))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |_, _, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(v) = weak.upgrade() {
                                            v.tabs.borrow_mut().insert(index, i);
                                            if let Some(run) = run {
                                                v.run(run, false, Some(value.clone()))
                                            }
                                            cx.notify()
                                        }
                                    }),
                                ),
                        )
                    }
                    d = d.gap_2().child(tabs);
                    if let Some(page) = pages.get(picked) {
                        for item in page["blocks"].as_array().into_iter().flatten().take(500) {
                            if *left == 0 {
                                break;
                            }
                            d = d.child(self.render(item, depth + 1, left, cx, field))
                        }
                    }
                }
            }
            "list" | "songs" | "covers" => {
                let more = b["more"]["@"].as_u64();
                let batches = self.batches.borrow();
                let batch = more.and_then(|r| batches.get(&r));
                let covers = kind == "covers";
                let mut rows = if covers {
                    div().flex().gap_3()
                } else {
                    column()
                };
                for item in b["items"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .chain(batch.into_iter().flat_map(|b| &b.rows))
                {
                    if *left == 0 {
                        break;
                    }
                    *left -= 1;
                    let mut line = if covers {
                        column().w(px(128.)).flex_none().gap_1()
                    } else {
                        row().p_2().rounded_lg()
                    };
                    if covers || item["coverUrl"].is_string() || !item["icon"].is_null() {
                        let size = if covers { 128. } else { 40. };
                        line = line.child(
                            self.picture(item, "coverUrl", size, accent)
                                .size(px(size))
                                .rounded_lg()
                                .overflow_hidden(),
                        )
                    }
                    line = line.child(
                        column()
                            .min_w_0()
                            .flex_1()
                            .child(div().truncate().child(text(item, &["title", "name"])))
                            .child(caption(text(item, &["detail", "artist", "subtitle"]))),
                    );
                    if let Some(val) = item["value"].as_str() {
                        line = line.child(caption(val.to_owned()))
                    }
                    rows = rows.child(if item["swipe"].is_object() || item["menu"].is_array() {
                        self.swipe(line, item, *left, accent, cx)
                    } else {
                        self.clickable(line, item, cx)
                    })
                }
                d = if covers {
                    d.child(rows.id(("block-covers", index)).overflow_x_scroll())
                } else {
                    d.child(rows)
                };
                if *left > 0
                    && let Some(run) = more
                    && !batch.is_some_and(|b| b.done)
                {
                    let label = if batch.is_some_and(|b| b.pending.is_some()) {
                        "加载中…"
                    } else if batch.is_some_and(|b| b.error.is_some()) {
                        "加载失败，点击重试"
                    } else {
                        "加载更多"
                    };
                    d = d.child(
                        self.action(
                            div()
                                .rounded_lg()
                                .px_3()
                                .py_2()
                                .text_color(rgb(accent))
                                .child(label),
                            run,
                            true,
                            cx,
                        ),
                    )
                }
            }
            "image" => {
                d = d.child(
                    self.picture(b, "url", 48., accent)
                        .w_full()
                        .aspect_ratio(num(&b["ratio"], 16. / 9., 5.).max(0.2))
                        .rounded_lg()
                        .overflow_hidden(),
                );
                if let Some(label) = b["caption"].as_str() {
                    d = d.child(caption(label.to_owned()))
                }
            }
            "icon" => {
                let size = num(&b["size"], 24., 240.).max(8.);
                d = self.picture(b, "", size, accent).size(px(size))
            }
            "divider" => d = d.h(px(1.)).bg(rgba(0x99999940)),
            _ => {
                let title = b
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| text(b, &["text", "title", "label"]));
                let heading = kind == "heading" || s == "title";
                d = d
                    .text_size(px(num(
                        &b["size"],
                        if heading {
                            18.
                        } else if s == "caption" {
                            13.
                        } else {
                            15.
                        },
                        96.,
                    )
                    .max(8.)))
                    .child(title);
                if heading || b["weight"].as_u64().unwrap_or(0) >= 600 {
                    d = d.font_weight(FontWeight::SEMIBOLD)
                }
                if let Some(c) = b["color"].as_str() {
                    d = d.text_color(rgba(color(c, accent)))
                }
                if s == "caption" {
                    d = d.opacity(0.7)
                }
                if b["lines"] == 1 {
                    d = d.truncate()
                }
                if let Some(detail) = b["detail"].as_str() {
                    d = d.child(caption(detail.to_owned()))
                }
                if kind == "button" || kind.is_empty() && b["title"].is_string() {
                    d = d.px_3().py_2().rounded_full().bg(rgba(accent << 8 | 40))
                }
            }
        }
        let d = self.transform(styled(d, s, accent), b, accent);
        self.clickable(d, b, cx)
    }
    fn clickable(self: &Rc<Self>, d: Div, b: &Value, cx: &Context<Player>) -> Div {
        if b["disabled"] == true || b["enabled"] == false {
            return d.opacity(0.5);
        }
        if let Some(run) = b["onClick"]["@"].as_u64() {
            let mut d = self.action(d, run, false, cx);
            if let Some(e) = self
                .batches
                .borrow()
                .get(&run)
                .and_then(|b| b.error.clone())
            {
                d = d.child(caption(e))
            }
            return d;
        }
        if self.view < 1 << 40
            && let Some(next) = link(b, "")
        {
            return d.cursor_pointer().on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, _, _, cx| {
                    cx.stop_propagation();
                    p.visit_mod(next.fresh(), cx)
                }),
            );
        }
        d
    }
}
