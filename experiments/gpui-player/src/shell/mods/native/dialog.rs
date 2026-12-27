use super::*;
mod embedded;

#[derive(Clone, Copy)]
pub(in crate::shell) enum Edit {
    Run(usize, usize),
    Default,
    Button(usize),
    Item(usize),
    Focus(usize),
    Pick(usize, usize),
    Slide(usize, f64),
    All(usize),
}
struct Row {
    title: String,
    detail: String,
    answer: Value,
    heading: bool,
    danger: bool,
}
impl Row {
    fn matches(&self, filter: &str) -> bool {
        filter.is_empty()
            || self.title.to_lowercase().contains(filter)
            || self.detail.to_lowercase().contains(filter)
    }
}
pub(in crate::shell) fn probe(d: Div, test: bool, name: String) -> Div {
    if !test {
        return d;
    }
    d.relative().child(
        canvas(
            |_, _, _| (),
            move |b: Bounds<Pixels>, _, w, _| {
                println!(
                    "FORM_READY {} {} {}",
                    name,
                    (f32::from(b.origin.x) + f32::from(b.size.width) * 0.5) * w.ui_zoom(),
                    (f32::from(b.origin.y) + f32::from(b.size.height) * 0.5) * w.ui_zoom()
                )
            },
        )
        .absolute()
        .inset_0()
        .size_full(),
    )
}
fn bar(accent: u32, t: f32) -> Div {
    div()
        .w_full()
        .h(px(6.))
        .rounded_full()
        .bg(rgba(accent << 8 | 0x33))
        .child(div().h_full().rounded_full().w(relative(t)).bg(rgb(accent)))
}
fn slider(id: u64, i: usize, t: f32, cx: &Context<Player>) -> Div {
    use std::{cell::Cell, rc::Rc};
    let bounds = Rc::new(Cell::new((0f32, 1f32)));
    let record = bounds.clone();
    let change = move |p: &mut Player, x: Pixels, cx: &mut Context<Player>| {
        let (left, width) = bounds.get();
        p.mod_action(
            Op::Form(id, Edit::Slide(i, ((f32::from(x) - left) / width) as f64)),
            cx,
        )
    };
    let click = change.clone();
    row()
        .relative()
        .h(px(26.))
        .w_full()
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |p, e: &MouseDownEvent, _, cx| click(p, e.position.x, cx)),
        )
        .on_mouse_move(cx.listener(move |p, e: &MouseMoveEvent, _, cx| {
            if e.dragging() {
                change(p, e.position.x, cx)
            }
        }))
        .child(
            canvas(
                |_, _, _| (),
                move |b: Bounds<Pixels>, _, _, _| {
                    record.set((b.origin.x.into(), f32::from(b.size.width).max(1.)))
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .child(bar(appearance::button_colors(cx).0, t))
        .child(
            div()
                .absolute()
                .left(relative(t))
                .ml(px(-6.))
                .size(px(12.))
                .rounded_full()
                .bg(rgb(appearance::button_colors(cx).0)),
        )
}
impl Form {
    fn active_field(&mut self) -> Option<&mut input::Field> {
        let i = self.active?;
        if i == self.fields.len() {
            return self.search.as_mut();
        }
        match &mut self.fields.get_mut(i)?.control {
            Control::Text(t) => Some(t),
            _ => None,
        }
    }
    pub(super) fn view(
        &self,
        id: u64,
        owner: &str,
        light: bool,
        focus: FocusHandle,
        test: bool,
        leaving: Option<f32>,
        win: &mut Window,
        cx: &Context<Player>,
    ) -> Div {
        let age = self.opened.elapsed().as_secs_f32();
        if let Some(page) = &self.page {
            page.visibility(win.is_window_active())
        }
        if age < 0.32 {
            win.request_animation_frame()
        }
        let t = chrome::ease((age / 0.32).min(1.), [0.2, 0.9, 0.3, 1.05]);
        let alpha = if let Some(out) = leaving {
            1. - chrome::ease(out, [0.42, 0., 1., 1.])
        } else {
            chrome::ease((age / 0.18).min(1.), [0., 0., 0.58, 1.])
        };
        let test = test && age >= 0.32;
        if test
            && !self.fields.is_empty()
            && self.complete()
            && gpui_renderer_wgpu::FRAME.get().is_none()
        {
            gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let (body, search) = self.content(id, owner, focus, test, leaving.is_some(), None, cx);
        self.frame(id, owner, test, leaving, light, t, alpha, body, search, cx)
    }
    pub(in crate::shell::mods) fn content(
        &self,
        id: u64,
        owner: &str,
        focus: FocusHandle,
        test: bool,
        leaving: bool,
        standalone: Option<bool>,
        cx: &Context<Player>,
    ) -> (Div, Option<Div>) {
        let action = |edit| Mod(Op::Form(id, edit));
        let accent = appearance::button_colors(cx).0;
        let filter = self.filter();
        let edit = |i: usize, t: &input::Field, placeholder: &str| {
            let d = if !leaving && self.active == Some(i) {
                row().child(t.view(focus.clone(), cx))
            } else {
                div()
                    .rounded_lg()
                    .p_2()
                    .bg(rgba(0x88889920))
                    .truncate()
                    .cursor_pointer()
                    .child(if t.value.is_empty() {
                        placeholder.to_string()
                    } else {
                        t.value.clone()
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| {
                            p.mod_action(Op::Form(id, Edit::Focus(i)), cx)
                        }),
                    )
            };
            probe(d, test, format!("text{i}"))
        };
        let options =
            |mut body: Div, rows: &[Row], field: Option<(usize, &BTreeSet<usize>, bool, usize)>| {
                let mut heading = None;
                for (j, r) in rows.iter().enumerate() {
                    if r.heading {
                        heading = Some(r.title.clone());
                        continue;
                    }
                    if !r.matches(&filter) {
                        continue;
                    }
                    if let Some(h) = heading.take() {
                        body = body.child(div().text_xs().opacity(0.7).child(h))
                    }
                    let (event, mark, disabled, name) = if let Some((i, picked, multi, max)) = field
                    {
                        let on = picked.contains(&j);
                        (
                            Edit::Pick(i, j),
                            if on {
                                "✓"
                            } else if multi {
                                "□"
                            } else {
                                "○"
                            },
                            multi && !on && picked.len() >= max,
                            format!("pick{i}-{j}"),
                        )
                    } else {
                        (Edit::Item(j), "", false, format!("item{j}"))
                    };
                    let d = row()
                        .rounded_lg()
                        .px_3()
                        .py_2()
                        .bg(rgba(0x9999aa16))
                        .when(disabled, |d| d.opacity(0.4))
                        .when(!disabled, |d| {
                            d.cursor_pointer()
                                .hover(|d| d.bg(rgba(0x9999aa36)))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |p, _, _, cx| {
                                        p.mod_action(Op::Form(id, event), cx)
                                    }),
                                )
                        })
                        .child(
                            column()
                                .flex_1()
                                .min_w_0()
                                .child(div().truncate().child(r.title.clone()))
                                .when(!r.detail.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_xs()
                                            .opacity(0.7)
                                            .truncate()
                                            .child(r.detail.clone()),
                                    )
                                }),
                        )
                        .child(div().text_color(rgb(accent)).child(mark));
                    body = body.child(probe(d, test, name))
                }
                body
            };
        let mut body = column().gap_2().text_sm();
        if !self.message.is_empty() {
            body = body.child(self.message.clone())
        }
        if let Some(p) = &self.progress {
            if let Some(v) = p.value {
                body = body
                    .child(bar(accent, v as f32))
                    .child(format!("{:.0}%", v * 100.))
            } else {
                body = body.child("处理中…")
            }
        }
        if let Some(page) = &self.page {
            if let Some(error) = &page.error {
                body = body.child(div().text_color(rgb(0xe45055)).child(error.clone()))
            } else if page.rev == 0 {
                body = body.child("加载中…")
            }
        }
        let prefix = self.page.as_ref().map_or(0, |p| p.blocks.len());
        let mut budget = 500;
        let render_field = |mut body: Div, i: usize| {
            let f = &self.fields[i];
            if let Control::Label(ref label) = f.control {
                body = body.child(div().flex_none().child(label.clone()));
                return body;
            }
            if let Control::Actions(ref items) = f.control {
                let mut group = row().gap_2().flex_wrap();
                for (j, b) in items.iter().enumerate() {
                    let title = words(&b["title"], 100);
                    if b["enabled"] == false || !b["onClick"]["@"].is_u64() {
                        group = group.child(div().opacity(0.5).child(title))
                    } else {
                        group = group.child(probe(
                            button(title, b["style"] != "text", action(Edit::Run(i, j)), cx),
                            test,
                            format!("run{i}-{j}"),
                        ))
                    }
                }
                body = body.child(group);
                return body;
            }
            let mut head = row().justify_between().child(
                div()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(f.title.clone()),
            );
            match &f.control {
                Control::Switch(b) => {
                    head = head.child(probe(
                        crate::shell::settings::toggle(
                            format!("mod-form-{i}"),
                            *b,
                            action(Edit::Pick(i, 0)),
                            cx,
                        ),
                        test,
                        format!("switch{i}"),
                    ))
                }
                Control::Slider { value, .. } => {
                    head = head.child(
                        format!("{value:.12}")
                            .trim_end_matches('0')
                            .trim_end_matches('.')
                            .to_string(),
                    )
                }
                Control::Choice {
                    options,
                    multiple: true,
                    min,
                    max,
                    picked,
                    ..
                } => {
                    let count = options.iter().filter(|r| !r.heading).count();
                    head = head.child(format!(
                        "已选 {} · {}–{}",
                        picked.len(),
                        min,
                        (*max).min(count)
                    ));
                    if *max >= count {
                        let all = options
                            .iter()
                            .enumerate()
                            .filter(|(_, r)| !r.heading && r.matches(&filter))
                            .all(|(j, _)| picked.contains(&j));
                        head = head.child(button(
                            if all { "取消全选" } else { "全选" },
                            false,
                            action(Edit::All(i)),
                            cx,
                        ))
                    }
                }
                _ => {}
            }
            body = body.child(head);
            if !f.description.is_empty() {
                body = body.child(div().text_xs().opacity(0.7).child(f.description.clone()))
            }
            match &f.control {
                Control::Text(t) => body = body.child(edit(i, t, "请输入")),
                Control::Slider {
                    value, min, max, ..
                } => {
                    body = body.child(probe(
                        slider(id, i, ((value - min) / (max - min)) as f32, cx),
                        test,
                        format!("slider{i}"),
                    ))
                }
                Control::Choice {
                    options: rows,
                    picked,
                    multiple,
                    max,
                    select,
                    ..
                } => {
                    if *select && rows.len() <= 5 && filter.is_empty() {
                        let mut buttons = row().flex_wrap();
                        for (j, r) in rows.iter().enumerate() {
                            buttons = buttons.child(probe(
                                button(
                                    r.title.clone(),
                                    picked.contains(&j),
                                    action(Edit::Pick(i, j)),
                                    cx,
                                )
                                .max_w_full()
                                .truncate(),
                                test,
                                format!("pick{i}-{j}"),
                            ))
                        }
                        body = body.child(buttons)
                    } else {
                        body = options(body, rows, Some((i, picked, *multiple, *max)))
                    }
                }
                _ => {}
            }
            body
        };
        for i in 0..self.fields.len() {
            if let Some(p) = &self.page
                && let Some(b) = p.blocks.get(i)
            {
                if i >= p.roots {
                    continue;
                }
                if let Some(probe) = standalone
                    && matches!(self.fields[i].control, Control::Label(_))
                    && !blocks::supported(b)
                {
                    body = entries(body, &json!([b]), "blocks", 0, probe, &mut budget, cx);
                    continue;
                }
                if blocks::supported(b)
                    && (standalone.is_some()
                        || !matches!(b["type"].as_str(), Some("button" | "buttons")))
                {
                    body = body.child(p.tree.bind(&p.service, owner, p.view, p.rev, test).render(
                        b,
                        0,
                        &mut budget,
                        cx,
                        &|b| {
                            let idx = b["_nativeField"].as_u64()? as usize;
                            (idx >= p.roots && idx < prefix)
                                .then(|| render_field(column().gap_2().min_w_0(), idx))
                        },
                    ));
                    continue;
                }
            }
            if i == prefix {
                body = options(body, &self.items, None)
            }
            body = render_field(body, i)
        }
        if prefix == self.fields.len() {
            body = options(body, &self.items, None)
        }
        (
            body,
            self.search
                .as_ref()
                .map(|t| edit(self.fields.len(), t, "搜索选项")),
        )
    }
    fn frame(
        &self,
        id: u64,
        owner: &str,
        test: bool,
        leaving: Option<f32>,
        light: bool,
        t: f32,
        alpha: f32,
        body: Div,
        search: Option<Div>,
        cx: &Context<Player>,
    ) -> Div {
        let action = |edit| Mod(Op::Form(id, edit));
        let mut footer = row().justify_end().flex_wrap().child(probe(
            button(
                if self.cancel.is_empty() {
                    "取消".into()
                } else {
                    self.cancel.clone()
                },
                false,
                Mod(Op::Answer(id, false)),
                cx,
            ),
            test,
            if self.progress.as_ref().is_some_and(|p| p.value == Some(0.6)) {
                "progress".into()
            } else {
                "cancel".into()
            },
        ));
        let submit = |label: String, event: Edit, danger: bool, name: String| {
            let d = if self.complete() {
                button(label, !danger, action(event), cx)
                    .when(danger, |d| d.text_color(rgb(0xe45055)))
            } else {
                div().px_3().opacity(0.4).text_sm().child(label)
            };
            probe(d, test && self.complete(), name)
        };
        if self.default_button() {
            footer = footer.child(submit(
                if self.confirm.is_empty() {
                    "确定".into()
                } else {
                    self.confirm.clone()
                },
                Edit::Default,
                false,
                "ok".into(),
            ))
        }
        for (i, b) in self.buttons.iter().enumerate() {
            footer = footer.child(submit(
                b.title.clone(),
                Edit::Button(i),
                b.danger,
                format!("button{i}"),
            ))
        }
        div()
            .absolute()
            .inset_0()
            .size_full()
            .occlude()
            .child(crate::backdrop(0x00000052, 0., 6., 1.1))
            .opacity(alpha)
            .p(px(24.))
            .when(self.progress.is_none() && leaving.is_none(), |d| {
                d.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| p.answer_mod(id, false, cx)),
                )
            })
            .flex()
            .justify_center()
            .items_center()
            .child(
                column()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .relative()
                    .top(px(8. * (1. - t)))
                    .w(px(
                        (if self.sheet { 560. } else { 420. }) * (0.96 + 0.04 * t)
                    ))
                    .max_w_full()
                    .max_h_full()
                    .rounded_2xl()
                    .shadow_lg()
                    .px(px(22.))
                    .pt(px(22.))
                    .pb(px(18.))
                    .gap_3()
                    .bg(rgb(if light { 0xffffff } else { 0x25242c }))
                    .child(
                        column()
                            .gap(px(2.))
                            .flex_none()
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .truncate()
                                    .child(self.title.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .opacity(0.75)
                                    .truncate()
                                    .child(format!("模组 · {owner}")),
                            ),
                    )
                    .children(search)
                    .child(
                        div()
                            .id(("mod-dialog-body", id as usize))
                            .min_h_0()
                            .max_h(px(500.))
                            .overflow_y_scroll()
                            .child(body),
                    )
                    .child(footer.flex_none().gap_2().mt_1()),
            )
    }
}
fn words(v: &Value, n: usize) -> String {
    v.as_str().unwrap_or_default().chars().take(n).collect()
}
fn list<'a>(v: &'a Value, k: &str) -> Result<&'a [Value], CallError> {
    if v[k].is_null() {
        return Ok(&[]);
    }
    v[k].as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{k} of a dialog is a list").into())
}
fn title(v: &Value) -> Result<String, CallError> {
    let t = words(&v["title"], 100);
    if t.trim().is_empty() {
        return Err("a dialog needs a title".into());
    }
    Ok(t)
}
fn rows(src: &[Value], buttons: bool) -> Result<Vec<Row>, CallError> {
    src.iter()
        .map(|v| {
            if buttons
                && !v["tone"].is_null()
                && !matches!(v["tone"].as_str(), Some("danger" | "normal"))
            {
                return Err("invalid button tone".into());
            }
            if !buttons && !v["type"].is_null() && v["type"] != "heading" {
                return Err("invalid item type".into());
            }
            let mut name = title(v)?;
            if buttons {
                name = name.chars().take(20).collect()
            }
            Ok(Row {
                title: name,
                detail: words(&v["detail"], 100),
                heading: !buttons && v["type"] == "heading",
                danger: v["tone"] == "danger",
                answer: if v["value"].is_null() {
                    v["title"].clone()
                } else {
                    v["value"].clone()
                },
            })
        })
        .collect()
}
enum Control {
    Label(String),
    Actions(Vec<Value>),
    Heading,
    Text(input::Field),
    Switch(bool),
    Slider {
        min: f64,
        max: f64,
        step: f64,
        value: f64,
    },
    Choice {
        options: Vec<Row>,
        multiple: bool,
        min: usize,
        max: usize,
        picked: BTreeSet<usize>,
        select: bool,
    },
}
struct Field {
    key: String,
    title: String,
    description: String,
    control: Control,
}
struct Progress {
    handle: Value,
    value: Option<f64>,
}
fn share_value(v: &Value) -> Result<Option<f64>, CallError> {
    if v.is_null() {
        return Ok(None);
    }
    v.as_f64()
        .filter(|n| (0.0..=1.001).contains(n))
        .map(|n| Some(n.min(1.)))
        .ok_or_else(|| "progress goes from 0 to 1".into())
}
pub(in crate::shell::mods) struct Form {
    pub(super) page: Option<embedded::PageState>,
    pub(super) back: Option<Value>,
    opened: std::time::Instant,
    title: String,
    message: String,
    confirm: String,
    cancel: String,
    sheet: bool,
    buttons: Vec<Row>,
    items: Vec<Row>,
    fields: Vec<Field>,
    pub(in crate::shell::mods) active: Option<usize>,
    search: Option<input::Field>,
    result: Option<Value>,
    progress: Option<Progress>,
}
fn editor(value: &str) -> input::Field {
    let mut f = input::Field::default();
    f.value = value.into();
    f.selection = 0..value.encode_utf16().count();
    f
}
fn choice(v: &Value, select: bool) -> Result<Control, CallError> {
    let raw = list(v, "options")?;
    let options = if select {
        raw.iter()
            .filter_map(|o| {
                let value = o.as_str().or_else(|| o["value"].as_str())?;
                Some(Row {
                    title: o["title"]
                        .as_str()
                        .unwrap_or(value)
                        .chars()
                        .take(100)
                        .collect(),
                    answer: json!(value),
                    heading: false,
                    danger: false,
                    detail: String::new(),
                })
            })
            .collect()
    } else {
        rows(raw, false)?
    };
    let count = options.iter().filter(|o| !o.heading).count();
    if !select && !v["multiple"].is_null() && !v["multiple"].is_boolean() {
        return Err("multiple is true or false".into());
    }
    let multiple = !select && v["multiple"] == true;
    let limit = |k: &str, default: usize| -> Result<usize, CallError> {
        if select || v[k].is_null() {
            Ok(default)
        } else {
            v[k].as_u64()
                .map(|n| n as usize)
                .ok_or_else(|| "invalid choice limit".into())
        }
    };
    let min = limit("min", usize::from(!multiple))?;
    let max = if multiple { limit("max", count)? } else { 1 };
    if count == 0 || min > count.min(max) {
        return Err("invalid choice range".into());
    }
    let mut picked = BTreeSet::new();
    let default = &v["default"];
    if !default.is_null() {
        let wanted = if multiple {
            list(v, "default")?
        } else {
            std::slice::from_ref(default)
        };
        for val in wanted {
            if picked.len() == max {
                break;
            }
            if let Some(i) = options.iter().position(|o| !o.heading && o.answer == *val) {
                picked.insert(i);
            }
        }
    }
    if select && picked.is_empty() {
        picked.insert(0);
    }
    Ok(Control::Choice {
        options,
        multiple,
        min,
        max,
        picked,
        select,
    })
}
impl Form {
    pub(in crate::shell::mods) fn read(v: Value, progress: bool) -> Result<Self, CallError> {
        if !v["style"].is_null() && !matches!(v["style"].as_str(), Some("sheet" | "dialog")) {
            return Err("invalid dialog style".into());
        }
        let items = rows(list(&v, "items")?, false)?;
        let buttons = rows(list(&v, "buttons")?, true)?;
        let raw = list(&v, "fields")?;
        if raw.len() > 20 || buttons.len() > 2 {
            return Err("too many fields or buttons".into());
        }
        let mut fields = vec![];
        let mut keys = BTreeSet::new();
        let mut count = items.len();
        for f in raw {
            let key = f["key"].as_str().unwrap_or_default();
            if f["type"] != "heading"
                && (key.len() > 64
                    || !key.starts_with(|c: char| c.is_ascii_alphabetic())
                    || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    || !keys.insert(key))
            {
                return Err("invalid or duplicate dialog field key".into());
            }
            let d = &f["default"];
            let control = match f["type"].as_str() {
                Some("heading") => Control::Heading,
                Some("text") => Control::Text(editor(d.as_str().unwrap_or_default())),
                Some("switch") => Control::Switch(d == true),
                Some("slider") => {
                    let min = f["min"].as_f64().unwrap_or(0.);
                    let max = f["max"].as_f64().unwrap_or(1.);
                    let step = f["step"].as_f64().unwrap_or(0.);
                    if min >= max
                        || !(max - min).is_finite()
                        || step < 0.
                        || step > 0. && !((max - min) / step).is_finite()
                    {
                        return Err("invalid slider range".into());
                    }
                    let value = d
                        .as_f64()
                        .filter(|x| (min..=max).contains(x))
                        .unwrap_or(min);
                    Control::Slider {
                        min,
                        max,
                        step,
                        value,
                    }
                }
                Some("choice" | "select") => {
                    count += list(f, "options")?.len();
                    choice(f, f["type"] == "select")?
                }
                _ => return Err("unknown dialog field type".into()),
            };
            fields.push(Field {
                key: key.into(),
                title: title(f)?,
                description: words(&f["description"], 100),
                control,
            })
        }
        if count > 500 {
            return Err("too many dialog rows".into());
        }
        let progress = if progress {
            Some(Progress {
                handle: v["handle"].clone(),
                value: share_value(&v["value"])?,
            })
        } else {
            None
        };
        Ok(Self {
            opened: std::time::Instant::now(),
            page: None,
            back: None,
            title: title(&v)?,
            message: words(&v["message"], if progress.is_some() { 200 } else { 4000 }),
            confirm: words(&v["confirm"], 20),
            cancel: words(&v["cancel"], 20),
            sheet: v["style"] == "sheet" || v["page"].is_object(),
            items,
            buttons,
            fields,
            progress,
            active: None,
            search: (count > 12).then(input::Field::default),
            result: None,
        })
    }
    fn complete(&self) -> bool {
        if self
            .page
            .as_ref()
            .is_some_and(|p| p.rev == 0 || p.error.is_some() || p.pending.is_some())
        {
            return false;
        }
        self.fields
            .iter()
            .all(|f| !matches!(&f.control,Control::Choice{min,picked,..} if picked.len()<*min))
    }
    fn default_button(&self) -> bool {
        self.progress.is_none() && self.buttons.is_empty() && self.items.iter().all(|r| r.heading)
    }
}
impl Field {
    fn value(&self) -> Value {
        match &self.control {
            Control::Heading | Control::Label(_) | Control::Actions(_) => Value::Null,
            Control::Text(t) => json!(t.value),
            Control::Switch(b) => json!(b),
            Control::Slider { value, .. } => json!(value),
            Control::Choice {
                options,
                picked,
                multiple,
                ..
            } => {
                let mut values = picked.iter().map(|i| &options[*i].answer);
                if *multiple {
                    json!(values.collect::<Vec<_>>())
                } else {
                    values.next().cloned().unwrap_or_default()
                }
            }
        }
    }
}
impl Form {
    pub(in crate::shell::mods) fn answer(&self) -> Value {
        if let Some(v) = &self.back {
            return v.clone();
        }
        let mut values = json!({});
        for (i, f) in self.fields.iter().enumerate() {
            let value = f.value();
            if matches!(
                f.control,
                Control::Heading | Control::Label(_) | Control::Actions(_)
            ) || self.page.as_ref().is_some_and(|p| {
                i < p.blocks.len() && (value.is_null() || f.key.is_empty() || f.key.contains('#'))
            }) {
                continue;
            }
            values[&f.key] = value;
        }
        if values == json!({}) {
            self.result.clone().unwrap_or(json!(true))
        } else if let Some(button) = &self.result {
            json!({"button":button,"values":values})
        } else {
            values
        }
    }
    fn filter(&self) -> String {
        self.search
            .as_ref()
            .map(|f| f.value.trim().to_lowercase())
            .unwrap_or_default()
    }
    fn edit(&mut self, edit: Edit) -> bool {
        if self.page.is_some() && self.page_edit(edit) {
            return false;
        }
        if self.progress.is_some() {
            return false;
        }
        match edit {
            Edit::Default => return self.default_button() && self.complete(),
            Edit::Button(i) if self.complete() => {
                if let Some(b) = self.buttons.get(i) {
                    self.result = Some(b.answer.clone());
                    return true;
                }
            }
            Edit::Item(i) => {
                if let Some(r) = self.items.get(i).filter(|r| !r.heading) {
                    self.back = Some(r.answer.clone());
                    return true;
                }
            }
            Edit::Focus(i)
                if matches!(
                    self.fields.get(i).map(|f| &f.control),
                    Some(Control::Text(_))
                ) || i == self.fields.len() && self.search.is_some() =>
            {
                self.active = Some(i)
            }
            Edit::Pick(i, j) if i < self.fields.len() => match &mut self.fields[i].control {
                Control::Switch(b) => *b = !*b,
                Control::Choice {
                    options,
                    multiple,
                    max,
                    picked,
                    ..
                } if j < options.len() && !options[j].heading => {
                    if !*multiple {
                        picked.clear();
                    }
                    if !picked.remove(&j) && picked.len() < *max {
                        picked.insert(j);
                    }
                }
                _ => {}
            },
            Edit::All(i) => {
                let filter = self.filter();
                if let Control::Choice {
                    options,
                    picked,
                    multiple: true,
                    max,
                    ..
                } = &mut self.fields[i].control
                {
                    let visible = options
                        .iter()
                        .enumerate()
                        .filter(|(_, o)| !o.heading && o.matches(&filter))
                        .map(|(j, _)| j)
                        .collect::<Vec<_>>();
                    if visible.iter().all(|j| picked.contains(j)) {
                        picked.retain(|j| !visible.contains(j))
                    } else {
                        for j in visible {
                            if picked.len() < *max {
                                picked.insert(j);
                            }
                        }
                    }
                }
            }
            Edit::Slide(i, t) => {
                if let Control::Slider {
                    min,
                    max,
                    step,
                    value,
                } = &mut self.fields[i].control
                {
                    let delta = (*max - *min) * t.clamp(0., 1.);
                    *value = (*min
                        + if *step > 0. {
                            (delta / *step).round() * *step
                        } else {
                            delta
                        })
                    .clamp(*min, *max)
                }
            }
            _ => {}
        }
        false
    }
}
impl Panel {
    pub(in crate::shell) fn dismiss_menu(&self) -> bool {
        if let Some(q) = self.question.as_ref() {
            return matches!(&q.decision,Decision::Dialog(f) if f.page.as_ref().is_some_and(|p|p.tree.dismiss_menu()));
        }
        self.stack.last().is_some_and(|v| v.tree.dismiss_menu())
    }
    pub(in crate::shell) fn page_input(&self) -> Option<u64> {
        if self.question.is_some() {
            return None;
        }
        self.stack.last()?.controls.as_ref()?.active?;
        Some(self.page_epoch | (1 << 63))
    }
    pub(in crate::shell) fn page_field(&mut self) -> &mut input::Field {
        let f = self.stack.last_mut().unwrap().controls.as_mut().unwrap();
        let Control::Text(t) = &mut f.fields[f.active.unwrap()].control else {
            unreachable!()
        };
        t
    }
    pub(in crate::shell) fn blur_page(&mut self) {
        if let Some(f) = self.stack.last_mut().and_then(|v| v.controls.as_mut()) {
            f.active = None
        }
    }
    pub(in crate::shell) fn typing(&self) -> bool {
        if self.question.is_none() {
            return self
                .editor
                .as_ref()
                .is_some_and(|(_, f)| f.active.is_some());
        }
        self.question
            .as_ref()
            .is_some_and(|q| matches!(&q.decision,Decision::Dialog(f) if f.active.is_some()))
    }
    pub(in crate::shell) fn dialog_field(&mut self) -> &mut input::Field {
        if let Some(q) = &mut self.question {
            return match &mut q.decision {
                Decision::Dialog(f) => f.active_field().unwrap_or(&mut q.sink),
                _ => &mut q.sink,
            };
        }
        self.editor
            .as_mut()
            .and_then(|(_, f)| f.active_field())
            .unwrap_or(&mut self.editor_sink)
    }
    pub(in crate::shell::mods) fn edit_dialog(&mut self, id: u64, edit: Edit) -> bool {
        if id == (self.page_epoch | (1 << 63))
            && self.question.is_none()
            && !self.busy
            && let Some(f) = self.stack.last_mut().and_then(|v| v.controls.as_mut())
        {
            f.edit(edit);
            return false;
        }
        if self.question_id() != Some(id) {
            return false;
        }
        if self.question.is_none()
            && let Some((_, f)) = &mut self.editor
        {
            return f.edit(edit);
        }
        if let Decision::Dialog(f) = &mut self.question.as_mut().unwrap().decision {
            return f.edit(edit);
        }
        false
    }
    pub(super) fn update_progress(&mut self, r: &HostRequest) -> Result<Value, CallError> {
        if !self.allowed(r, Permission::Dialog) {
            return Err("没有权限".into());
        }
        let v: Value =
            serde_json::from_str(r.input.get()).map_err(|_| CallError::new("参数错误"))?;
        if let Some(q) = &mut self.question
            && !q.request.1.is_closed()
            && q.request.0.mod_id == r.mod_id
            && let Decision::Dialog(f) = &mut q.decision
            && let Some(p) = &mut f.progress
            && p.handle == v["handle"]
        {
            if let Some(value) = v.get("value") {
                p.value = share_value(value)?
            }
            if v["message"].is_string() {
                f.message = words(&v["message"], 200)
            }
            return Ok(json!(true));
        }
        Ok(json!(false))
    }
}
