use super::*;
use std::ops::Range;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Local,
    Cloud,
    PlaylistFilter,
    RecentFilter,
    Settings,
    Explore,
    Address,
    Username,
    Password,
    Remote(bool),
    DavUser,
    SyncTarget(bool),
    Route(bool),
    SyncUser,
    SyncSecret(bool),
    RemoteSecret(bool),
    ServerSearch,
    Room(usize),
    ModLogin(usize),
    Lyrics,
    DownloadName,
    Create,
    Rename,
    OnlineList(Option<u64>),
}

#[derive(Default)]
pub(super) struct Field {
    pub multiline: bool,
    pub kind: Option<Kind>,
    pub value: String,
    pub selection: Range<usize>,
    marked: Option<Range<usize>>,
}
impl Field {
    fn secret(&self) -> bool {
        matches!(
            self.kind,
            Some(Kind::Password | Kind::RemoteSecret(_) | Kind::SyncSecret(_) | Kind::ModLogin(_))
        ) || (self.kind == Some(Kind::Room(2)) && self.value.contains("://"))
    }
    pub fn new(kind: Kind, value: String) -> Self {
        Self {
            kind: Some(kind),
            multiline: false,
            selection: 0..value.encode_utf16().count(),
            value,
            marked: None,
        }
    }
    fn byte(&self, n: usize) -> usize {
        let mut units = 0;
        for (i, c) in self.value.char_indices() {
            if units >= n {
                return i;
            }
            units += c.len_utf16();
        }
        self.value.len()
    }
    fn replace(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        composition: bool,
        sel: Option<Range<usize>>,
    ) {
        let r = range
            .or(self.marked.take())
            .unwrap_or_else(|| self.selection.clone());
        let start = self.byte(r.start);
        let end = self.byte(r.end).max(start);
        let off = self.value[..start].encode_utf16().count();
        let mut remaining = if matches!(self.kind, Some(Kind::OnlineList(_))) {
            50usize.saturating_sub(off + self.value[end..].encode_utf16().count())
        } else {
            usize::MAX
        };
        let text: String = text
            .chars()
            .filter(|c| !c.is_control() || self.multiline && *c == '\n')
            .take(if self.multiline { 262144 } else { 2048 })
            .take_while(|c| {
                let Some(left) = remaining.checked_sub(c.len_utf16()) else {
                    return false;
                };
                remaining = left;
                true
            })
            .collect();
        if self.multiline && self.value.len() - (end - start) + text.len() > 1024 * 1024 {
            return;
        }
        self.value.replace_range(start..end, &text);
        let len = text.encode_utf16().count();
        self.marked = (composition && len > 0).then_some(off..off + len);
        let s = sel.unwrap_or(len..len);
        self.selection = off + s.start.min(len)..off + s.end.min(len);
    }
    pub fn view(&self, focus: FocusHandle, cx: &Context<Player>) -> Div {
        let entity = cx.entity();
        let i = self.byte(self.selection.start);
        let j = self.byte(self.selection.end).max(i);
        row()
            .relative()
            .flex_1()
            .min_w_0()
            .rounded_lg()
            .bg(rgba(0x8773ff35))
            .p_2()
            .child(
                div()
                    .w_full()
                    .when(!self.multiline, |d| d.truncate())
                    .child(if self.secret() {
                        format!(
                            "{}│{}",
                            "•".repeat(self.value[..i].chars().count()),
                            "•".repeat(self.value[i..].chars().count())
                        )
                    } else {
                        format!(
                            "{}│{}{}",
                            &self.value[..i],
                            &self.value[i..j],
                            &self.value[j..]
                        )
                    }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(&focus, ElementInputHandler::new(bounds, entity), cx);
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}
impl Player {
    fn field(&mut self) -> &mut Field {
        let s = self.shell.as_mut().unwrap();
        if s.tags.is_some() {
            let tags = s.tags.as_mut().unwrap();
            return &mut tags.fields[tags.active];
        }
        if s.picker.is_some() {
            return &mut s.picker.as_mut().unwrap().field;
        }
        if s.mods.question_id().is_some() {
            return s.mods.dialog_field();
        }
        if s.page == Page::ModPage && !s.expanded && s.mods.page_input().is_some() {
            return s.mods.page_field();
        }
        if s.editing() {
            s.editor.active()
        } else {
            &mut s.field
        }
    }
    pub(crate) fn keys(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        use super::Action::*;
        let key = e.keystroke.key.as_str();
        let s = self.shell.as_ref().unwrap();
        if s.page == Page::Downloads && !s.files.pending.is_empty() {
            cx.stop_propagation();
            if key == "escape" {
                self.act(Files(downloads::Op::Dismiss), cx)
            }
            return;
        }
        if s.page == Page::Netease && s.cloud.confirming_library() {
            cx.stop_propagation();
            if key == "escape" {
                self.act(Manage(cloud::Change::Cancel), cx)
            }
            return;
        }
        if let Some(tags) = &self.shell.as_ref().unwrap().tags {
            use library::tags::Op;
            if tags.saving {
                cx.stop_propagation();
                return;
            }
            if tags.fields[tags.active].marked.is_some() {
                return;
            }
            let op = match key {
                "escape" => Op::Close,
                "tab" => {
                    Op::Focus((tags.active + if e.keystroke.modifiers.shift { 2 } else { 1 }) % 3)
                }
                "enter" if !e.is_held => Op::Save,
                "enter" => return,
                _ => return self.edit_key(e, w, cx, false),
            };
            cx.stop_propagation();
            self.act(Tags(op), cx);
            return;
        }
        if self.shell.as_ref().unwrap().catalog.pending == Some(library::Op::ClearRecent) {
            cx.stop_propagation();
            if key == "escape" {
                self.act(DismissClearRecent, cx);
            }
            return;
        }
        if self.shell.as_ref().unwrap().picker.is_some() {
            if self.field().kind.is_some() && key != "escape" {
                return self.edit_key(e, w, cx, false);
            }
            cx.stop_propagation();
            if key == "escape" {
                self.act(ClosePicker, cx)
            }
            return;
        }
        if self.shell.as_ref().unwrap().queue_panel.blocks_input() {
            cx.stop_propagation();
            if !self.shell.as_ref().unwrap().queue_panel.is_open() {
                return;
            }
            if key == "escape" {
                if e.is_held {
                    return;
                }
                if self.shell.as_mut().unwrap().queue_panel.dismiss_menu() {
                    cx.notify();
                } else {
                    self.act(ToggleQueue, cx);
                }
            } else if !self.queue_sort_key(key, cx) {
                self.shortcut(key, e.keystroke.modifiers, e.is_held, cx);
            }
            return;
        }
        if self.select_key(key, cx) {
            return;
        }
        if self.shell.as_ref().unwrap().player_comments.is_open() {
            cx.stop_propagation();
            if key == "escape" {
                self.act(Thread(comments::Op::Close), cx);
            }
            return;
        }
        let s = self.shell.as_ref().unwrap();
        if key == "escape"
            && (s.page == Page::ModPage || s.mods.question_id().is_some())
            && s.mods.dismiss_menu()
        {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if s.page == Page::ModPage
            && !s.expanded
            && let Some(id) = s.mods.page_input()
        {
            match key {
                "escape" => self.shell.as_mut().unwrap().mods.blur_page(),
                "enter" if self.field().marked.is_none() && !e.is_held => {
                    self.act(Mod(mods::Op::Form(id, mods::Edit::Default)), cx)
                }
                "enter" => return,
                _ => return self.edit_key(e, w, cx, false),
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let modal = s.mods.question_id();
        if let Some(id) = modal {
            if key == "escape" {
                self.act(Mod(mods::Op::Answer(id, false)), cx)
            } else if key == "enter" {
                if self.field().marked.is_some() {
                    return;
                }
                if !e.is_held && self.shell.as_ref().unwrap().mods.typing() {
                    self.act(Mod(mods::Op::Form(id, mods::Edit::Default)), cx)
                }
            } else if self.shell.as_ref().unwrap().mods.typing() {
                return self.edit_key(e, w, cx, false);
            }
            cx.stop_propagation();
            return;
        }
        if self.shell.as_ref().unwrap().recorder.target.is_some() {
            self.shortcut(key, e.keystroke.modifiers, e.is_held, cx);
            cx.stop_propagation();
            return;
        }
        if self.menu_key(key, cx) {
            cx.stop_propagation();
            return;
        }
        let ctrl = e.keystroke.modifiers.control || e.keystroke.modifiers.platform;
        let editing = self.shell.as_ref().unwrap().editing();
        if editing || self.field().kind.is_some() && !self.shell.as_ref().unwrap().expanded {
            return self.edit_key(e, w, cx, editing);
        }
        if self.shortcut(key, e.keystroke.modifiers, e.is_held, cx) {
            cx.stop_propagation();
            return;
        }
        match key {
            "o" if ctrl => self.act(Import(e.keystroke.modifiers.shift), cx),
            "escape"
                if !self.shell.as_ref().unwrap().expanded
                    && self.shell.as_ref().unwrap().batch.is_some() =>
            {
                self.act(Batch(batch::Op::Cancel), cx);
            }
            "a" if ctrl && !self.shell.as_ref().unwrap().expanded => {
                let s = self.shell.as_ref().unwrap();
                if s.page != Page::Queue
                    && !s.comments.open()
                    && (!s.visible.is_empty()
                        || (matches!(s.page, Page::Netease | Page::Stats)
                            && s.cloud.song_count() > 0))
                {
                    self.act(Batch(batch::Op::Begin), cx);
                    self.act(Batch(batch::Op::All), cx);
                }
            }
            "escape" if self.shell.as_ref().unwrap().expanded => self.act(
                if self.shell.as_ref().unwrap().sheet.open
                    && self.shell.as_ref().unwrap().sheet.view != sheet::View::Main
                {
                    Subpage(sheet::View::Main)
                } else if self.shell.as_ref().unwrap().sheet.open {
                    More
                } else {
                    Expand
                },
                cx,
            ),
            _ => {}
        }
    }
    fn edit_key(
        &mut self,
        e: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
        editing: bool,
    ) {
        use super::Action::*;
        let key = e.keystroke.key.as_str();
        let ctrl = e.keystroke.modifiers.control || e.keystroke.modifiers.platform;
        if self.field().marked.is_some() {
            return;
        }
        let field = self.field();
        let r = field.selection.clone();
        let len = field.value.encode_utf16().count();
        let prev = r.start.saturating_sub(
            field.value[..field.byte(r.start)]
                .chars()
                .next_back()
                .map_or(0, char::len_utf16),
        );
        let next = r.end
            + field.value[field.byte(r.end)..]
                .chars()
                .next()
                .map_or(0, char::len_utf16);
        match key {
            "escape" if editing => self.act(Subpage(sheet::View::Main), cx),
            "enter" if editing && field.multiline && !ctrl => {
                field.replace(None, "\n", false, None)
            }
            "enter" if editing => self.act(Editor(editor::Op::Save), cx),
            "escape" => self.act(Cancel, cx),
            "enter" => self.act(Submit, cx),
            "a" if ctrl => field.selection = 0..len,
            "c" | "x" if ctrl && !field.secret() => {
                cx.write_to_clipboard(ClipboardItem::new_string(
                    field.value[field.byte(r.start)..field.byte(r.end)].into(),
                ));
                if key == "x" {
                    field.replace(None, "", false, None)
                }
            }
            "v" if ctrl => {
                if let Some(v) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    field.replace(None, &v, false, None)
                }
            }
            "backspace" | "delete" => {
                if r.is_empty() {
                    field.selection = if key == "delete" {
                        r.start..next
                    } else {
                        prev..r.end
                    };
                }
                field.replace(None, "", false, None);
            }
            "left" | "right" | "home" | "end" => {
                let p = match key {
                    "home" => 0,
                    "end" => len,
                    "left" if r.is_empty() => prev,
                    "left" => r.start,
                    _ if r.is_empty() => next,
                    _ => r.end,
                };
                field.selection = p..p;
            }
            _ => return,
        }
        self.changed(w, cx);
        cx.stop_propagation();
    }
    fn changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.field().kind, Some(Kind::Local | Kind::RecentFilter))
            || self
                .shell
                .as_ref()
                .is_some_and(|s| s.page == Page::Home && s.home.full.is_some())
        {
            self.refresh()
        }
        w.notify_text_input_changed(&self.shell.as_ref().unwrap().focus);
        cx.notify();
    }
}
impl EntityInputHandler for Player {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        out: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let f = self.field();
        if f.secret() {
            return None;
        }
        let a = f.byte(r.start);
        let b = f.byte(r.end).max(a);
        *out = Some(f.value[..a].encode_utf16().count()..f.value[..b].encode_utf16().count());
        Some(f.value[a..b].into())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.field().selection.clone(),
            reversed: false,
        })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let n = self.field().value.encode_utf16().count();
        self.field().selection = r.start.min(n)..r.end.max(r.start).min(n);
        self.changed(w, cx);
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.field().value.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let s = self.shell.as_ref()?;
        if let Some(tags) = &s.tags {
            &tags.fields[tags.active]
        } else if let Some(picker) = &s.picker {
            &picker.field
        } else if s.editing() {
            s.editor.current()
        } else {
            &s.field
        }
        .marked
        .clone()
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.field().marked = None;
        self.changed(w, cx)
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field().replace(r, text, false, None);
        self.changed(w, cx)
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        text: &str,
        s: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field().replace(r, text, true, s);
        self.changed(w, cx)
    }
    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        b: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(b)
    }
    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.field().selection.end)
    }
}
