use super::*;
use std::rc::Rc;

#[derive(gpui::IntoElement)]
pub(super) struct Field {
    id: String,
    display: String,
    name: Option<Entity<Layout>>,
    player: WeakEntity<Player>,
    submit: Rc<dyn Fn(&str) -> Option<Edit>>,
}

pub(super) fn number(
    id: String,
    display: String,
    [min, max, step]: [f32; 3],
    unit: &'static str,
    edit: Rc<dyn Fn(f32) -> Edit>,
    player: WeakEntity<Player>,
) -> Field {
    Field {
        id,
        display,
        name: None,
        player,
        submit: Rc::new(move |text| {
            let value = text.trim().trim_end_matches('%').parse::<f32>().ok()?;
            if !value.is_finite() {
                return None;
            }
            let scaled = if unit == "%" { value / 100. } else { value };
            let steps = ((scaled.clamp(min, max) - min) / step).round();
            Some(edit((min + steps * step).clamp(min, max)))
        }),
    }
}
pub(super) fn name(layout: Entity<Layout>, cx: &Context<Player>) -> Field {
    let text = layout.read(cx).name.borrow().clone();
    Field {
        id: "preset-name".into(),
        display: if text.is_empty() {
            "预设名称（最多 24 字）".into()
        } else {
            text
        },
        name: Some(layout),
        player: cx.weak_entity(),
        submit: Rc::new(|_| None),
    }
}

impl gpui::RenderOnce for Field {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = w.use_keyed_state(
            SharedString::from(format!("dsp-input-{}", self.id)),
            cx,
            |_, cx| (cx.focus_handle(), RefCell::new(String::new())),
        );
        let focus = state.read(cx).0.clone();
        let editing = focus.is_focused(w);
        let accent = appearance::button_colors(cx).0;
        let text = if editing {
            format!("{}│", state.read(cx).1.borrow())
        } else {
            self.display
        };
        let named = self.name.is_some();
        let start = state.clone();
        let name = self.name.clone();
        let mut item = row()
            .h(px(28.))
            .px_2()
            .rounded_lg()
            .cursor_text()
            .text_color(rgb(accent))
            .when(named, |d| d.min_w(px(180.)).bg(rgba(0x92929e14)))
            .hover(move |d| d.bg(rgba(accent << 8 | 0x18)))
            .track_focus(&focus)
            .child(text)
            .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                let focus = start.read(cx).0.clone();
                if !focus.is_focused(w) {
                    *start.read(cx).1.borrow_mut() = name
                        .as_ref()
                        .map(|l| l.read(cx).name.borrow().clone())
                        .unwrap_or_default();
                    w.focus(&focus, cx);
                    w.refresh();
                }
            });
        if editing {
            let end = state.clone();
            let finish = move |commit: bool, w: &mut Window, cx: &mut App| {
                let (focus, draft) = end.read(cx);
                let draft = draft.take();
                if commit && let Some(layout) = &self.name {
                    layout.read(cx).name.replace(draft.clone());
                }
                let restore = focus.is_focused(w);
                let _ = self.player.update(cx, |player, cx| {
                    if restore && let Some(s) = &player.shell {
                        w.focus(&s.focus, cx);
                    }
                    if commit && let Some(edit) = (self.submit)(&draft) {
                        player.edit_dsp(edit, cx);
                    }
                });
                w.refresh();
            };
            let blur = finish.clone();
            item = item
                .bg(rgba(accent << 8 | 0x20))
                .on_mouse_down_out(move |_, w, cx| blur(true, w, cx))
                .on_key_down(move |e: &KeyDownEvent, w, cx| {
                    cx.stop_propagation();
                    let key = e.keystroke.key.as_str();
                    if matches!(key, "enter" | "escape" | "tab") {
                        return finish(key != "escape", w, cx);
                    }
                    let ctrl = e.keystroke.modifiers.control || e.keystroke.modifiers.platform;
                    let paste = if ctrl && key == "v" {
                        cx.read_from_clipboard().and_then(|v| v.text())
                    } else {
                        None
                    };
                    let mut draft = state.read(cx).1.borrow_mut();
                    match key {
                        "backspace" => {
                            draft.pop();
                        }
                        "delete" => draft.clear(),
                        _ => {
                            let input = match paste.as_deref() {
                                Some(text) => text.trim(),
                                None if ctrl => return,
                                None if e.keystroke.key_char.is_some() => {
                                    e.keystroke.key_char.as_deref().unwrap_or_default()
                                }
                                None if named && key == "space" => " ",
                                None if key.chars().count() == 1 => key,
                                _ => return,
                            };
                            let left = 24usize.saturating_sub(draft.chars().count());
                            draft.extend(
                                input
                                    .chars()
                                    .filter(|c| {
                                        !c.is_control()
                                            && (named || c.is_ascii_digit() || ".-+".contains(*c))
                                    })
                                    .take(left),
                            );
                        }
                    }
                    w.refresh();
                });
        }
        item
    }
}
