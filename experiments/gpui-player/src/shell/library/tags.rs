use super::*;
use input::Field;

#[derive(Clone, Copy)]
pub(in crate::shell) enum Op {
    Open(usize),
    Focus(usize),
    Close,
    Save,
}

pub(in crate::shell) struct Dialog {
    path: PathBuf,
    pub(in crate::shell) fields: [Field; 3],
    pub(in crate::shell) active: usize,
    pub(in crate::shell) saving: bool,
    error: String,
}

impl Shell {
    pub(in crate::shell) fn tag_action(&mut self, op: Op, cx: &mut Context<Player>) {
        if self.tags.as_ref().is_some_and(|d| d.saving) {
            return;
        }
        match op {
            Op::Open(index) => {
                let Some(t) = self
                    .tracks
                    .get(index)
                    .filter(|t| t.source == neri_model::TrackSource::Local)
                else {
                    return;
                };
                let fields = [
                    t.title.as_str(),
                    song_row::artist(&t.artist),
                    song_row::album(&t.album),
                ]
                .map(|v| Field::new(Kind::Rename, v.to_owned()));
                self.tags = Some(Dialog {
                    path: PathBuf::from(&t.url),
                    fields,
                    active: 0,
                    saving: false,
                    error: String::new(),
                });
            }
            Op::Focus(i) => {
                if let Some(d) = &mut self.tags {
                    d.active = i
                }
            }
            Op::Close => self.tags = None,
            Op::Save => {
                let Some(d) = &mut self.tags else { return };
                let [title, artist, album] = d.fields.each_ref().map(|f| f.value.trim().to_owned());
                if title.is_empty() || artist.is_empty() || album.is_empty() {
                    d.error = "请填写标题、歌手和专辑".into();
                    return;
                }
                if d.fields
                    .iter()
                    .any(|f| f.value.encode_utf16().count() > 1000)
                {
                    d.error = "每项标签最多填写 1000 个字符".into();
                    return;
                }
                let path = d.path.clone();
                let Some(root) = path.parent().map(PathBuf::from) else {
                    return;
                };
                d.saving = true;
                d.error.clear();
                cx.spawn(async move |this, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            neri_library::library::local_file_tags::edit_tags(
                                &root, &path, &title, &artist, &album,
                            )
                        })
                        .await;
                    let _ = this.update(cx, |p, cx| {
                        let s = p.shell.as_mut().unwrap();
                        match result {
                            Ok(()) => {
                                s.tags = None;
                                s.show_notice("文件标签已保存".into(), cx);
                                s.scan(vec![], cx);
                            }
                            Err(e) => {
                                if let Some(d) = &mut s.tags {
                                    d.saving = false;
                                    d.error = e.to_string()
                                }
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }
}
impl Player {
    pub(crate) fn tag_dialog(&self, cx: &mut Context<Self>) -> Option<Div> {
        let s = self.shell.as_ref()?;
        let d = s.tags.as_ref()?;
        let valid = d
            .fields
            .iter()
            .all(|f| !f.value.trim().is_empty() && f.value.encode_utf16().count() <= 1000);
        let mut panel = column()
            .relative()
            .w(px(480.))
            .max_w_full()
            .gap_3()
            .p_5()
            .rounded(px(20.))
            .shadow_lg()
            .text_color(rgb(if s.state.light { 0x222228 } else { 0xf5f5fa }))
            .child(crate::backdrop(s.state.card() << 8 | 0xdb, 20., 26., 1.35))
            .child(
                row()
                    .gap_2()
                    .child(symbol(79, 22.).text_color(rgb(s.state.accent())))
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("编辑文件标签"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .opacity(0.82)
                    .child("保存后直接写入本地音频文件，保留原有封面、歌词和其他标签"),
            )
            .child(
                div().truncate().opacity(0.65).text_size(px(12.)).child(
                    d.path
                        .display()
                        .to_string()
                        .trim_start_matches(r"\\?\")
                        .to_owned(),
                ),
            );
        for (i, label) in ["标题", "歌手", "专辑"].into_iter().enumerate() {
            panel = panel.child(
                row()
                    .gap_3()
                    .cursor_text()
                    .child(label)
                    .child(if i == d.active {
                        d.fields[i].view(s.focus.clone(), cx)
                    } else {
                        div()
                            .flex_1()
                            .rounded_lg()
                            .p_2()
                            .truncate()
                            .bg(rgba(0x99999922))
                            .child(d.fields[i].value.clone())
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| p.act(Tags(Op::Focus(i)), cx)),
                    ),
            );
        }
        panel = panel
            .when(!d.error.is_empty(), |p| {
                p.child(div().text_color(rgb(0xfa6464)).child(d.error.clone()))
            })
            .child(row().justify_end().gap_2().when_else(
                d.saving,
                |r| r.child("正在保存…"),
                |r| {
                    r.child(button("取消", false, Tags(Op::Close), cx))
                        .child(if valid {
                            button("保存到文件", true, Tags(Op::Save), cx)
                        } else {
                            row()
                                .rounded_full()
                                .h(px(34.))
                                .px_3()
                                .bg(rgba(0x99999933))
                                .text_size(px(13.))
                                .opacity(0.45)
                                .child("保存到文件")
                        })
                },
            ))
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation());
        Some(
            div()
                .absolute()
                .inset_0()
                .size_full()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .child(crate::backdrop(0x00000055, 0., 6., 1.))
                .child(panel)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Tags(Op::Close), cx)),
                ),
        )
    }
}
