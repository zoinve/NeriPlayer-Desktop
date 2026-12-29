use super::*;
use crate::local::Lyrics;
use neri_library::lyrics::parser::{merge_roman, merge_translation, parse_auto};
use sheet::View;
use std::collections::BTreeMap;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Edits {
    info: BTreeMap<String, ([String; 3], [String; 3])>,
    pub lyrics: BTreeMap<String, [String; 3]>,
}
fn info(t: &TrackInfo) -> [String; 3] {
    [
        t.title.clone(),
        t.artist.clone(),
        t.cover_url.clone().unwrap_or_default(),
    ]
}
fn set(t: &mut TrackInfo, data: &[String; 3]) {
    t.title = data[0].clone();
    t.artist = data[1].clone();
    t.cover_url = (!data[2].is_empty()).then(|| data[2].clone());
}
impl Edits {
    pub fn apply(&self, t: &mut TrackInfo) {
        if let Some((_, data)) = self.info.get(&t.url) {
            set(t, data)
        }
    }
}
fn text(lyrics: &Lyrics) -> [String; 3] {
    use std::fmt::Write;
    let mut out: [String; 3] = Default::default();
    let yrc = lyrics.lines.iter().any(|l| !l.words.is_empty());
    for l in lyrics.lines.iter() {
        let ms = l.start_ms;
        let time = format!("[{:02}:{:02}.{:03}]", ms / 60000, ms / 1000 % 60, ms % 1000);
        if yrc {
            let _ = write!(out[0], "[{ms},{}]", l.duration_ms);
            if l.words.is_empty() {
                out[0].push_str(&l.text)
            }
            for w in &l.words {
                let _ = write!(out[0], "({},{},0){}", w.start_ms, w.duration_ms, w.text);
            }
            out[0].push('\n');
        } else {
            let _ = writeln!(out[0], "{time}{}", l.text);
        }
        for (idx, value) in [(1, &l.translation), (2, &l.roman)] {
            if let Some(v) = value {
                let _ = writeln!(out[idx], "{time}{v}");
            }
        }
    }
    out
}
pub(super) fn parse(data: &[String; 3]) -> Result<Lyrics, &'static str> {
    let mut lines = parse_auto(data[0].trim());
    if lines.is_empty() && !data[0].trim().is_empty() {
        return Err("未识别时间轴，请检查 LRC / YRC 格式");
    }
    if data[1..]
        .iter()
        .any(|s| !s.trim().is_empty() && (lines.is_empty() || parse_auto(s).is_empty()))
    {
        return Err("请检查原文及翻译、音译时间轴");
    }
    merge_translation(&mut lines, &data[1]);
    merge_roman(&mut lines, &data[2]);
    Ok(Lyrics::from_lines(lines))
}
#[derive(Clone, Copy)]
pub(super) enum Op {
    Open(bool),
    Focus(usize),
    Save,
    Restore,
    Clear,
}
#[derive(Default)]
pub(super) struct Draft {
    target: String,
    lyric: bool,
    fields: [input::Field; 3],
    index: usize,
    error: &'static str,
}
impl Draft {
    pub fn active(&mut self) -> &mut input::Field {
        &mut self.fields[self.index]
    }
    pub fn current(&self) -> &input::Field {
        &self.fields[self.index]
    }
    pub fn view(&self, focus: FocusHandle, h: f32, cx: &Context<Player>) -> Div {
        let click = |op| {
            cx.listener(move |p: &mut Player, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                p.act(Action::Editor(op), cx)
            })
        };
        let chip = |label: &'static str, active: bool, op| {
            div()
                .px_3()
                .py_2()
                .rounded_lg()
                .cursor_pointer()
                .when(active, |d| d.bg(rgba(0x9977ff70)))
                .hover(|d| d.bg(rgba(0xffffff26)))
                .child(label)
                .on_mouse_down(MouseButton::Left, click(op))
        };
        let mut d = column().flex_none().p_2().gap_2();
        if self.lyric {
            d = d
                .child(
                    row().gap_1().children(
                        ["原文", "翻译", "音译"]
                            .into_iter()
                            .enumerate()
                            .map(|(i, label)| chip(label, self.index == i, Op::Focus(i))),
                    ),
                )
                .child(
                    div()
                        .id(("lyric-text", self.index))
                        .h(px((h - 310.).clamp(125., 360.)))
                        .overflow_y_scroll()
                        .rounded_lg()
                        .bg(rgba(0xffffff09))
                        .child(
                            row()
                                .items_start()
                                .child(self.fields[self.index].view(focus, cx)),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .opacity(0.7)
                        .child("LRC / YRC · 回车换行，Ctrl + Enter 应用"),
                );
        } else {
            for (i, label) in ["歌曲名称", "歌手", "封面地址"].into_iter().enumerate() {
                d = d
                    .child(div().opacity(0.7).text_size(px(12.)).child(label))
                    .child(
                        row()
                            .cursor_text()
                            .on_mouse_down(MouseButton::Left, click(Op::Focus(i)))
                            .when_else(
                                self.index == i,
                                |r| r.child(self.fields[i].view(focus.clone(), cx)),
                                |r| {
                                    r.child(
                                        div()
                                            .rounded_lg()
                                            .p_2()
                                            .flex_1()
                                            .truncate()
                                            .bg(rgba(0xffffff10))
                                            .child(self.fields[i].value.clone()),
                                    )
                                },
                            ),
                    );
            }
        }
        d.when(!self.error.is_empty(), |d| {
            d.child(div().text_color(rgb(0xffb2aa)).child(self.error))
        })
        .child(
            row()
                .justify_between()
                .child(if self.lyric {
                    chip("清空草稿", false, Op::Clear)
                } else {
                    chip("恢复原信息", false, Op::Restore)
                })
                .child(chip(
                    if self.lyric { "应用歌词" } else { "保存" },
                    true,
                    Op::Save,
                )),
        )
    }
}
impl Shell {
    pub(super) fn editing(&self) -> bool {
        self.expanded
            && self.sheet.open
            && matches!(self.sheet.view, View::InfoEdit | View::LyricEdit)
    }
}
impl Player {
    pub(super) fn verify_editor(&mut self, cx: &mut Context<Self>) {
        let run = |p: &mut Self, op, cx: &mut Context<Self>| p.act(Action::Editor(op), cx);
        let before = info(self.audio.as_ref().unwrap().queue.current().unwrap());
        run(self, Op::Open(false), cx);
        self.shell.as_mut().unwrap().editor.active().value = "测试歌曲".into();
        run(self, Op::Save, cx);
        assert_eq!(
            self.audio.as_ref().unwrap().queue.current().unwrap().title,
            "测试歌曲"
        );
        run(self, Op::Open(false), cx);
        run(self, Op::Restore, cx);
        assert_eq!(
            info(self.audio.as_ref().unwrap().queue.current().unwrap()),
            before
        );
        run(self, Op::Open(true), cx);
        self.shell.as_mut().unwrap().editor.target = "other".into();
        run(self, Op::Save, cx);
        assert!(self.shell.as_ref().unwrap().state.edits.lyrics.is_empty());
        println!("PASS metadata edit, restore and reject stale lyric target");
        run(self, Op::Open(true), cx);
        run(self, Op::Focus(1), cx);
        self.shell.as_mut().unwrap().editor.active().value = "[00:00.000]Edited translation".into();
        run(self, Op::Save, cx);
        let s = self.shell.as_ref().unwrap();
        let saved: State = serde_json::from_slice(&serde_json::to_vec(&s.state).unwrap()).unwrap();
        let lyrics = parse(saved.edits.lyrics.values().next().unwrap()).unwrap();
        let l = &lyrics.lines[0];
        assert_eq!(l.translation.as_deref(), Some("Edited translation"));
        assert_eq!(l.roman.as_deref(), Some("ce shi chuang kou"));
        assert_eq!(l.words[1].start_ms, 900);
        println!(
            "PASS three-track editor YRC timing, translation and romanization after state roundtrip"
        );
        run(
            self,
            Op::Open(std::env::var_os("NERI_INFO_CAPTURE").is_none()),
            cx,
        );
    }
    pub(super) fn edit_current(&mut self, op: Op, cx: &mut Context<Self>) {
        let Some(a) = self.audio.as_mut() else { return };
        let Some(t) = a.queue.current() else { return };
        let s = self.shell.as_mut().unwrap();
        let key = t.url.clone();
        let d = &mut s.editor;
        if let Op::Open(lyric) = op {
            let values = if lyric {
                s.state
                    .edits
                    .lyrics
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| text(&a.lyrics))
            } else {
                info(t)
            };
            *d = Draft {
                target: key,
                lyric,
                fields: values.map(|value| {
                    let mut field = input::Field::default();
                    field.multiline = lyric;
                    field.value = value;
                    field
                }),
                ..Default::default()
            };
            s.sheet.navigate(if lyric {
                View::LyricEdit
            } else {
                View::InfoEdit
            });
            return;
        }
        if key != d.target {
            d.error = "当前歌曲已切换，请重新打开编辑器";
            return;
        }
        match op {
            Op::Focus(i) => {
                d.index = i;
                return;
            }
            Op::Clear => {
                for f in &mut d.fields {
                    *f = Default::default();
                    f.multiline = true
                }
                d.error = "应用后将清空当前歌曲的歌词";
                return;
            }
            Op::Save if d.lyric => {
                let data = std::array::from_fn(|i| d.fields[i].value.clone());
                match parse(&data) {
                    Ok(l) => {
                        a.lyrics = l;
                        s.matches.reset();
                        s.state.edits.lyrics.insert(key, data);
                    }
                    Err(e) => {
                        d.error = e;
                        return;
                    }
                }
            }
            Op::Save | Op::Restore => {
                let original = s
                    .state
                    .edits
                    .info
                    .get(&key)
                    .map(|p| p.0.clone())
                    .unwrap_or_else(|| info(t));
                let data = if matches!(op, Op::Restore) {
                    s.state.edits.info.remove(&key);
                    original
                } else {
                    let data: [String; 3] =
                        std::array::from_fn(|i| d.fields[i].value.trim().into());
                    if data[0].is_empty() {
                        d.error = "请填写歌曲名称";
                        return;
                    }
                    if !data[2].is_empty()
                        && data[2] != original[2]
                        && crate::artwork::address(&data[2]).is_none()
                    {
                        d.error = "请使用支持的音乐平台封面地址";
                        return;
                    }
                    s.state
                        .edits
                        .info
                        .insert(key.clone(), (original, data.clone()));
                    data
                };
                let changed = t.cover_url.as_deref().unwrap_or_default() != data[2];
                for x in a
                    .queue
                    .tracks
                    .iter_mut()
                    .chain(s.tracks.iter_mut())
                    .chain(s.state.remote.iter_mut())
                    .filter(|x| x.url == key)
                {
                    set(x, &data)
                }
                s.resume.changed();
                if changed {
                    self.load_current_cover(cx)
                }
            }
            _ => return,
        }
        let s = self.shell.as_mut().unwrap();
        s.save();
        s.sheet.navigate(View::Main);
        self.refresh()
    }
    pub(super) fn load_current_cover(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.audio.as_ref().and_then(|a| a.queue.current()) else {
            return;
        };
        let key = t.url.clone();
        let url = t.cover_url.clone();
        let local = t.source == neri_model::TrackSource::Local;
        let request = std::sync::Arc::new(());
        self.audio.as_mut().unwrap().cover_request = Some(request.clone());
        let delayed = self.shell.as_ref().is_some_and(|s| s.smoke)
            && url.as_deref() == Some("https://fixture.music.126.net/delayed.png");
        cx.spawn(async move |this, cx| {
            if delayed {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(750))
                    .await;
            }
            let raw = url.clone();
            let cover = cx
                .background_executor()
                .spawn(async move {
                    if delayed {
                        return crate::artwork::local(Some("Benchmark.png"));
                    }
                    let raw = raw.as_deref()?;
                    if crate::artwork::address(raw).is_some() {
                        crate::artwork::remote(raw)
                    } else if local {
                        crate::artwork::local(Some(raw))
                    } else {
                        None
                    }
                })
                .await;
            let _ = this.update(cx, |p, cx| {
                if let Some(a) = p.audio.as_mut()
                    && a.cover_request
                        .as_ref()
                        .is_some_and(|current| std::sync::Arc::ptr_eq(current, &request))
                    && a.queue
                        .current()
                        .is_some_and(|t| t.url == key && t.cover_url == url)
                {
                    a.cover_request = None;
                    a.cover = cover;
                    cx.notify()
                } else if delayed {
                    println!("PASS ignored stale delayed cover after rapid navigation");
                }
            });
        })
        .detach();
    }
}
