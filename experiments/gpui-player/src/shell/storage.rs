use super::*;
use std::{cell::Cell, fs, io, path::Path, rc::Rc};

const STEP: usize = 256;
const MAX: usize = 512 * 1024;

pub(super) fn normalize(mb: usize) -> usize {
    (mb.clamp(STEP, MAX) + STEP / 2) / STEP * STEP
}

fn size_label(bytes: u64) -> String {
    let mut value = bytes as f64;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if value < 1024. || unit == "TB" {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.;
    }
    unreachable!()
}

enum Panel {
    Usage,
    Clear(bool),
    Location {
        parent: Option<PathBuf>,
        target: PathBuf,
        relocate: bool,
    },
}

#[derive(Default)]
pub(super) struct Session {
    edit: Option<(FocusHandle, String)>,
    preview: Option<usize>,
    panel: Option<(FocusHandle, Panel)>,
    moving: bool,
    clearing: bool,
    message: Option<String>,
}

fn open_panel(s: &mut Shell, panel: Panel, w: &mut Window, cx: &mut Context<Player>) {
    let focus = cx.focus_handle();
    w.focus(&focus, cx);
    s.diagnostics.storage.panel = Some((focus, panel));
    cx.notify();
}

fn dismiss(p: &mut Player, w: &mut Window, cx: &mut Context<Player>) {
    let s = p.shell.as_mut().unwrap();
    if matches!(s.diagnostics.storage.panel, Some((_, Panel::Clear(_)))) {
        open_panel(s, Panel::Usage, w, cx);
    } else {
        s.diagnostics.storage.panel = None;
        w.focus(&s.focus, cx);
        cx.notify();
    }
}

fn commit(p: &mut Player, mb: usize, cx: &mut Context<Player>) {
    let mb = normalize(mb);
    if p.shell.as_ref().unwrap().state.prefs.limit != mb {
        p.edit_preference(preferences::Edit::Limit(mb), cx);
    }
    cx.notify();
}

fn finish_edit(p: &mut Player, save: bool, w: &mut Window, cx: &mut Context<Player>) {
    let s = p.shell.as_mut().unwrap();
    let Some((focus, draft)) = s.diagnostics.storage.edit.take() else {
        return;
    };
    if focus.is_focused(w) {
        w.focus(&s.focus, cx);
    }
    if save && let Ok(mb) = draft.parse() {
        commit(p, mb, cx);
    }
    cx.notify();
}

pub(super) fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    #[cfg(windows)]
    {
        if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{share}");
        }
        if let Some(drive) = text.strip_prefix(r"\\?\")
            && drive.as_bytes().get(1..3) == Some(b":\\")
        {
            return drive.to_owned();
        }
    }
    text.into_owned()
}

pub(super) struct PathHint(pub(super) String);
impl Render for PathHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(480.))
            .p_2()
            .rounded_md()
            .bg(rgb(0x303038))
            .text_color(rgb(0xffffff))
            .text_size(px(12.))
            .child(self.0.clone())
    }
}

impl Shell {
    fn limit_value(&self, mb: usize, cx: &Context<Player>) -> Div {
        let accent = self.state.accent();
        let value = row()
            .h(px(24.))
            .w(px(104.))
            .rounded_md()
            .px_1()
            .text_size(px(13.))
            .text_color(rgb(accent))
            .cursor_text()
            .hover(move |d| d.bg(rgba(accent << 8 | 0x18)));
        if let Some((focus, draft)) = &self.diagnostics.storage.edit {
            value
                .track_focus(focus)
                .border_1()
                .border_color(rgb(accent))
                .child(if draft.is_empty() {
                    format!("{mb} MB")
                } else {
                    format!("{draft}│ MB")
                })
                .on_key_down(cx.listener(|p, e: &KeyDownEvent, w, cx| {
                    cx.stop_propagation();
                    let Some((_, text)) = &mut p.shell.as_mut().unwrap().diagnostics.storage.edit
                    else {
                        return;
                    };
                    match e.keystroke.key.as_str() {
                        "enter" | "tab" => finish_edit(p, true, w, cx),
                        "escape" => finish_edit(p, false, w, cx),
                        "backspace" => {
                            text.pop();
                        }
                        k if text.len() < 6 && k.len() == 1 && k.as_bytes()[0].is_ascii_digit() => {
                            text.push_str(k)
                        }
                        _ => return,
                    }
                    cx.notify();
                }))
                .on_mouse_down_out(cx.listener(|p, _, w, cx| finish_edit(p, true, w, cx)))
        } else {
            value
                .child(if mb < 1024 {
                    format!("{mb} MB")
                } else {
                    format!("{:.1} GB", mb as f64 / 1024.)
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, w, cx| {
                        let focus = cx.focus_handle();
                        w.focus(&focus, cx);
                        p.shell.as_mut().unwrap().diagnostics.storage.edit =
                            Some((focus, String::new()));
                        cx.notify();
                    }),
                )
        }
    }

    fn limit_slider(&self, mb: usize, cx: &Context<Player>) -> Div {
        let accent = self.state.accent();
        let fraction = (mb - STEP) as f32 / (MAX - STEP) as f32;
        let bounds = Rc::new(Cell::new((0_f32, 1_f32)));
        let record = bounds.clone();
        let at = move |x: Pixels| {
            let (left, width) = bounds.get();
            let t = ((f32::from(x) - left) / width).clamp(0., 1.);
            normalize(STEP + (t * (MAX - STEP) as f32).round() as usize)
        };
        let down = at.clone();
        let drag = at.clone();
        // Only commit on release: configure_cache schedules a disk prune.
        let release =
            move |p: &mut Player, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Player>| {
                if p.shell
                    .as_mut()
                    .unwrap()
                    .diagnostics
                    .storage
                    .preview
                    .take()
                    .is_some()
                {
                    commit(p, at(e.position.x), cx);
                }
            };
        row()
            .relative()
            .w(relative(0.42))
            .max_w(px(240.))
            .h(px(32.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, e: &MouseDownEvent, _, cx| {
                    p.shell.as_mut().unwrap().diagnostics.storage.preview =
                        Some(down(e.position.x));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |p, e: &MouseMoveEvent, _, cx| {
                let preview = &mut p.shell.as_mut().unwrap().diagnostics.storage.preview;
                if preview.is_some() && e.dragging() {
                    *preview = Some(drag(e.position.x));
                    cx.notify();
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(release.clone()))
            .on_mouse_up_out(MouseButton::Left, cx.listener(release))
            .child(
                canvas(
                    |_, _, _| (),
                    move |b: Bounds<Pixels>, _, _, _| {
                        record.set((f32::from(b.origin.x), f32::from(b.size.width).max(1.)));
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .child(
                div()
                    .w_full()
                    .h(px(6.))
                    .rounded_full()
                    .bg(rgba(accent << 8 | 0x30))
                    .child(
                        div()
                            .w(relative(fraction))
                            .h_full()
                            .rounded_full()
                            .bg(rgb(accent)),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(fraction))
                    .ml(px(-3.))
                    .rounded_full()
                    .w(px(6.))
                    .h(px(if self.diagnostics.storage.preview.is_some() {
                        28.
                    } else {
                        22.
                    }))
                    .bg(rgb(accent)),
            )
    }

    pub(super) fn storage_preferences(&self, cx: &Context<Player>) -> Vec<Div> {
        let ui = &self.diagnostics.storage;
        let prefs = &self.state.prefs;
        let mb = ui.preview.unwrap_or(prefs.limit);
        let accent = self.state.accent();
        let card = |icon, title: &'static str, description: Div| {
            row()
                .gap_3()
                .min_h(px(72.))
                .flex_none()
                .px_4()
                .py_3()
                .rounded(px(16.))
                .when(!self.state.has_glass(), |d| d.bg(rgb(self.state.card())))
                .children(self.state.glass_layer(16.))
                .child(symbol(icon, 22.).text_color(rgb(accent)))
                .child(
                    column()
                        .min_w_0()
                        .flex_1()
                        .gap_1()
                        .child(preferences::tr(title))
                        .child(description),
                )
        };
        let location = prefs
            .location()
            .map(|p| display_path(&p))
            .unwrap_or_else(|| "目录不可用".into());
        let desc = column()
            .gap_1()
            .text_size(px(13.))
            .opacity(0.68)
            .child(
                div()
                    .id("storage-path")
                    .truncate()
                    .child(location.clone())
                    .tooltip(move |_, cx| cx.new(|_| PathHint(location.clone())).into()),
            )
            .child(
                if ui.moving {
                    "正在搬移缓存，请稍候…"
                } else {
                    ui.message
                        .as_deref()
                        .unwrap_or("封面缓存的存放目录，可改到空间更大的磁盘")
                }
                .to_owned(),
            );
        let chip = |label: &'static str, op: LocationOp| {
            row()
                .px_3()
                .h(px(30.))
                .text_size(px(13.))
                .rounded_full()
                .bg(rgba(accent << 8 | 0x14))
                .child(preferences::tr(label))
                .when(ui.moving || ui.clearing || self.smoke, |d| d.opacity(0.4))
                .when(!ui.moving && !ui.clearing && !self.smoke, |d| {
                    d.cursor_pointer()
                        .hover(move |d| d.bg(rgba(accent << 8 | 0x30)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, w, cx| location_action(p, op, w, cx)),
                        )
                })
        };
        vec![
            card(3, "缓存大小上限", self.limit_value(mb, cx)).child(self.limit_slider(mb, cx)),
            card(37, "缓存位置", desc).child(
                row()
                    .gap_1()
                    .flex_wrap()
                    .max_w(relative(0.55))
                    .child(chip("更改…", LocationOp::Choose))
                    .child(chip("打开", LocationOp::Open))
                    .when(prefs.cache_dir.is_some(), |d| {
                        d.child(chip("恢复默认", LocationOp::Reset))
                    }),
            ),
        ]
    }
}

#[derive(Clone, Copy)]
enum LocationOp {
    Open,
    Choose,
    Reset,
}

fn location_action(p: &mut Player, op: LocationOp, w: &mut Window, cx: &mut Context<Player>) {
    let s = p.shell.as_mut().unwrap();
    if s.smoke || s.diagnostics.storage.moving {
        return;
    }
    match op {
        LocationOp::Open => {
            if let Some(path) = s.state.prefs.location()
                && fs::create_dir_all(&path).is_ok()
            {
                cx.open_with_system(&path);
            } else {
                s.diagnostics.storage.message = Some("无法打开缓存目录".into());
                cx.notify();
            }
        }
        LocationOp::Reset => ask_location(s, None, w, cx),
        LocationOp::Choose => {
            let dialog = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("选择封面缓存目录".into()),
            });
            cx.spawn_in(w, async move |this, cx| {
                let Ok(Ok(Some(paths))) = dialog.await else {
                    return;
                };
                let Some(dir) = paths.into_iter().next() else {
                    return;
                };
                let _ = this.update_in(cx, |p, w, cx| {
                    if let Some(s) = &mut p.shell
                        && s.page == Page::Settings
                        && s.settings.tab == settings::Tab::Storage
                    {
                        ask_location(s, Some(dir), w, cx);
                    }
                });
            })
            .detach();
        }
    }
}

fn ask_location(s: &mut Shell, parent: Option<PathBuf>, w: &mut Window, cx: &mut Context<Player>) {
    let Some(root) = parent
        .clone()
        .or_else(|| state_file()?.parent().map(PathBuf::from))
    else {
        return;
    };
    let target = root.join("NeriPlayer-Covers");
    if let Some(old) = s.state.prefs.location() {
        if target == old || root == old {
            return;
        }
        if target.starts_with(&old) || old.starts_with(&target) {
            s.diagnostics.storage.message = Some("新旧缓存目录不能互相包含".into());
            cx.notify();
            return;
        }
    }
    open_panel(
        s,
        Panel::Location {
            parent,
            target,
            relocate: true,
        },
        w,
        cx,
    );
}

// Match artwork::disk's cache namespace. Never move a whole user-selected folder.
fn relocate_covers(old: Option<PathBuf>, target: &Path, relocate: bool) -> io::Result<usize> {
    fs::create_dir_all(target)?;
    if !target.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("invalid directory"));
    }
    tempfile::NamedTempFile::new_in(target)?;
    let Some(old) = old else { return Ok(0) };
    if !old.try_exists()? {
        return Ok(0);
    }
    let from = old.canonicalize()?;
    let to = target.canonicalize()?;
    if !old.symlink_metadata()?.is_dir() || to.starts_with(&from) || from.starts_with(&to) {
        return Err(io::Error::other("invalid cache roots"));
    }
    let mut failed = 0;
    for entry in old.read_dir()? {
        let Ok(entry) = entry else {
            failed += 1;
            continue;
        };
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_file()) || !crate::artwork::disk::cache_name(&path)
        {
            continue;
        }
        let handle = || -> io::Result<()> {
            if relocate {
                let mut tmp = tempfile::NamedTempFile::new_in(target)?;
                io::copy(&mut fs::File::open(&path)?, &mut tmp)?;
                tmp.persist_noclobber(target.join(entry.file_name()))
                    .map_err(|e| e.error)?;
            }
            fs::remove_file(&path)
        };
        if handle().is_err() {
            failed += 1;
        }
    }
    Ok(failed)
}

pub(super) fn verify_relocation() -> io::Result<()> {
    let old = tempfile::tempdir()?;
    let new = tempfile::tempdir()?;
    let name = format!("{}.cover", "a".repeat(64));
    let file = old.path().join(&name);
    let other = old.path().join("family.cover");
    fs::write(&file, b"cover")?;
    fs::write(&other, b"other")?;
    let move_files = || relocate_covers(Some(old.path().to_owned()), new.path(), true);
    assert_eq!(move_files()?, 0);
    assert!(!file.exists());
    fs::write(&file, b"duplicate")?;
    assert_eq!(move_files()?, 1);
    assert_eq!(fs::read(new.path().join(name))?, b"cover");
    assert_eq!(fs::read(&file)?, b"duplicate");
    assert_eq!(fs::read(other)?, b"other");
    println!(
        "PASS isolated cache relocation preserves unrelated files and both copies on conflict"
    );
    Ok(())
}

fn confirm(p: &mut Player, w: &mut Window, cx: &mut Context<Player>) {
    let s = p.shell.as_mut().unwrap();
    match &s.diagnostics.storage.panel {
        Some((_, Panel::Clear(false))) => return,
        Some((_, Panel::Clear(true))) => {
            dismiss(p, w, cx);
            p.system_action(diagnostics::Op::ClearCache, cx);
            // disk::trim updates its usage counter on the writer thread.
            let s = p.shell.as_mut().unwrap();
            if !s.smoke && crate::artwork::disk::usage() != 0 {
                s.diagnostics.storage.clearing = true;
                cx.spawn(async move |this, cx| {
                    for _ in 0..30 {
                        cx.background_executor()
                            .timer(Duration::from_millis(100))
                            .await;
                        if crate::artwork::disk::usage() == 0 {
                            break;
                        }
                    }
                    let _ = this.update(cx, |p, cx| {
                        if let Some(s) = &mut p.shell {
                            s.diagnostics.storage.clearing = false;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            cx.notify();
            return;
        }
        Some((_, Panel::Location { .. })) if !s.smoke && !s.diagnostics.storage.moving => {}
        _ => return dismiss(p, w, cx),
    }
    let Some((
        _,
        Panel::Location {
            parent,
            target,
            relocate,
        },
    )) = s.diagnostics.storage.panel.take()
    else {
        return;
    };
    w.focus(&s.focus, cx);
    s.diagnostics.storage.moving = true;
    let old = s.state.prefs.location();
    cx.spawn(async move |this, cx| {
        let result = cx
            .background_executor()
            .spawn(async move { relocate_covers(old, &target, relocate) })
            .await;
        let _ = this.update(cx, |p, cx| {
            let Some(s) = &mut p.shell else { return };
            s.diagnostics.storage.moving = false;
            let message = match result {
                Ok(failed) => {
                    s.state.prefs.cache_dir = parent;
                    s.state.prefs.configure_cache();
                    s.save();
                    if failed == 0 {
                        "缓存位置已更改".into()
                    } else {
                        format!("缓存位置已更改，{failed} 个文件未能处理，仍留在原位置")
                    }
                }
                Err(_) => "更改缓存位置失败，请检查目录和写入权限".into(),
            };
            s.diagnostics.storage.message = Some(message);
            cx.notify();
        });
    })
    .detach();
    cx.notify();
}

#[derive(gpui::IntoElement)]
struct Overlay(Div, Div, &'static str);
impl gpui::RenderOnce for Overlay {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        let size = w.viewport_size();
        let dialog = self
            .1
            .id("storage-dialog")
            .overflow_y_scroll()
            .w(px(456.).min(size.width - px(32.)))
            .max_h(size.height - px(48.));
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                self.0
                    .w(size.width)
                    .h(size.height)
                    .child(dialog.with_animation(
                        self.2,
                        Animation::new(Duration::from_millis(200)),
                        |d, t| {
                            let f = ease(t, [0.2, 0., 0., 1.]);
                            d.opacity(f).mt(px(24. * (1. - f)))
                        },
                    )),
            ),
        )
        .priority(8)
    }
}

fn toggle(p: &mut Player, cx: &mut Context<Player>) {
    match &mut p.shell.as_mut().unwrap().diagnostics.storage.panel {
        Some((_, Panel::Clear(v) | Panel::Location { relocate: v, .. })) => *v = !*v,
        _ => return,
    }
    cx.notify();
}

impl Shell {
    pub(super) fn storage_details(&self, cx: &Context<Player>) -> Div {
        let ui = &self.diagnostics.storage;
        let accent = self.state.accent();
        let danger = if self.state.light { 0xba1a1a } else { 0xffb4ab };
        let card = self
            .system_card(
                3,
                "存储占用详情",
                "按分类查看缓存和下载".into(),
                symbol(41, 20.).opacity(0.3),
            )
            .cursor_pointer()
            .hover(move |d| d.bg(rgba(accent << 8 | 0x19)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|p, _, w, cx| {
                    open_panel(p.shell.as_mut().unwrap(), Panel::Usage, w, cx)
                }),
            );
        let root = column().child(card);
        let Some((focus, panel)) = &ui.panel else {
            return root;
        };
        let shade = div()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000080))
            .track_focus(focus)
            .on_key_down(cx.listener(|p, e: &KeyDownEvent, w, cx| {
                cx.stop_propagation();
                match e.keystroke.key.as_str() {
                    "escape" => dismiss(p, w, cx),
                    "enter" => confirm(p, w, cx),
                    "space" => toggle(p, cx),
                    _ => {}
                }
            }))
            .on_any_mouse_down(cx.listener(|p, _, w, cx| {
                cx.stop_propagation();
                dismiss(p, w, cx);
            }));
        let (title, icon) = match panel {
            Panel::Usage => ("存储占用详情", 3),
            Panel::Clear(_) => ("清除缓存", 26),
            Panel::Location { .. } => ("更改缓存位置", 37),
        };
        let mut dialog = column()
            .gap_3()
            .rounded(px(28.))
            .p_6()
            .bg(rgb(self.state.card()))
            .text_size(px(14.))
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .child(
                row()
                    .child(symbol(icon, 24.).text_color(rgb(accent)))
                    .child(
                        div()
                            .text_size(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    ),
            );
        let check = |on: bool, label: &'static str, note: &'static str| {
            row()
                .p_3()
                .rounded_lg()
                .cursor_pointer()
                .hover(move |d| d.bg(rgba(accent << 8 | 0x14)))
                .child(
                    row()
                        .justify_center()
                        .size(px(19.))
                        .flex_none()
                        .rounded_sm()
                        .border_1()
                        .border_color(rgb(accent))
                        .when(on, |d| {
                            d.bg(rgb(accent))
                                .child(div().text_color(rgb(0xffffff)).child("✓"))
                        }),
                )
                .child(
                    column()
                        .min_w_0()
                        .flex_1()
                        .gap_1()
                        .child(label)
                        .child(div().text_size(px(12.)).opacity(0.68).child(note)),
                )
                .on_mouse_down(MouseButton::Left, cx.listener(|p, _, _, cx| toggle(p, cx)))
        };
        match panel {
            Panel::Usage => {
                let disk = crate::artwork::disk::usage();
                let downloads = self.files.metadata.values().map(|v| v.0).sum::<u64>();
                let item = |label: &'static str, desc: String, bytes: u64| {
                    row()
                        .py_2()
                        .child(
                            column()
                                .flex_1()
                                .gap_1()
                                .child(label)
                                .child(div().text_size(px(12.)).opacity(0.68).child(desc)),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(size_label(bytes)),
                        )
                };
                let heading = |text: &'static str| {
                    div().text_size(px(13.)).text_color(rgb(accent)).child(text)
                };
                dialog = dialog
                    .child(heading("可清理缓存"))
                    .child(item("图片缓存", "磁盘中的封面图片".into(), disk))
                    .child(item(
                        "首页封面缓存",
                        "内存估算，不计入磁盘占用".into(),
                        self.home.browse.cache_bytes(),
                    ))
                    .child(heading("下载"))
                    .child(
                        item(
                            "已下载文件",
                            format!("{} 首 · 点击管理", self.files.metadata.len()),
                            downloads,
                        )
                        .cursor_pointer()
                        .hover(move |d| d.text_color(rgb(accent)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, w, cx| {
                                dismiss(p, w, cx);
                                p.act(Action::Go(Page::Downloads), cx);
                            }),
                        ),
                    )
                    .child(
                        row()
                            .justify_between()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("磁盘占用合计")
                            .child(size_label(disk.saturating_add(downloads))),
                    )
                    .child(
                        row()
                            .rounded_lg()
                            .p_3()
                            .text_color(rgb(danger))
                            .child(symbol(26, 18.))
                            .child(if ui.clearing {
                                "正在清除缓存…"
                            } else {
                                "清除缓存"
                            })
                            .when(ui.moving || ui.clearing, |d| d.opacity(0.4))
                            .when(!ui.moving && !ui.clearing, |d| {
                                d.cursor_pointer()
                                    .hover(move |d| d.bg(rgba(danger << 8 | 0x14)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|p, _, w, cx| {
                                            open_panel(
                                                p.shell.as_mut().unwrap(),
                                                Panel::Clear(true),
                                                w,
                                                cx,
                                            )
                                        }),
                                    )
                            }),
                    );
            }
            Panel::Clear(checked) => {
                dialog = dialog
                    .child("清除后需要重新加载封面，不影响已下载的歌曲。")
                    .child(check(*checked, "图片缓存", "清除磁盘和内存中的封面图片"));
            }
            Panel::Location {
                target, relocate, ..
            } => {
                dialog = dialog
                    .child("封面缓存将改存到：")
                    .child(
                        div()
                            .p_3()
                            .rounded_lg()
                            .bg(rgba(accent << 8 | 0x12))
                            .child(display_path(&target)),
                    )
                    .child(check(
                        *relocate,
                        "搬移现有缓存",
                        if *relocate {
                            "把已有缓存移到新位置，缓存较多时需要一些时间"
                        } else {
                            "不搬移：删除原位置的缓存，从头重新缓存"
                        },
                    ));
            }
        }
        let usage = matches!(panel, Panel::Usage);
        let disabled = matches!(panel, Panel::Clear(false));
        let destructive = matches!(
            panel,
            Panel::Clear(_)
                | Panel::Location {
                    relocate: false,
                    ..
                }
        );
        let choice = |label: &'static str| {
            row()
                .px_4()
                .py_2()
                .rounded_full()
                .text_color(rgb(accent))
                .child(label)
        };
        let actions = row()
            .justify_end()
            .when(!usage, |r| {
                r.child(
                    choice("取消")
                        .cursor_pointer()
                        .hover(move |d| d.bg(rgba(accent << 8 | 0x16)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|p, _, w, cx| dismiss(p, w, cx)),
                        ),
                )
            })
            .child(
                choice(if usage { "关闭" } else { "确认" })
                    .when(destructive, |d| d.text_color(rgb(danger)))
                    .when(disabled, |d| d.opacity(0.4))
                    .when(!disabled, |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.bg(rgba(accent << 8 | 0x16)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|p, _, w, cx| confirm(p, w, cx)),
                            )
                    }),
            );
        root.child(Overlay(shade, dialog.child(actions), title))
    }
}
