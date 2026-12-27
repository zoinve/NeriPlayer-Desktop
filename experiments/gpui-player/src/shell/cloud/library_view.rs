use super::*;
use crate::shell::Action;
use std::time::Instant;

// Keep only presentation data for the exit transition, never a pending mutation.
pub(super) struct Dialog {
    opened: Instant,
    closing: Option<Instant>,
    icon: u8,
    title: &'static str,
    text: String,
    confirm: &'static str,
    danger: bool,
    valid: bool,
}

#[derive(gpui::IntoElement)]
struct LibraryItem {
    key: (&'static str, usize),
    content: Div,
    active: bool,
    color: u32,
    hint: Option<&'static str>,
}
impl gpui::RenderOnce for LibraryItem {
    fn render(self, win: &mut Window, cx: &mut App) -> impl IntoElement {
        use std::cell::RefCell;
        let state = win.use_keyed_state(self.key, cx, |_, _| {
            (
                false,
                RefCell::new(chrome::Transition::default()),
                RefCell::new(chrome::Transition::default()),
            )
        });
        let (hover, ink, selected) = state.read(cx);
        let curve = [0.2, 0., 0., 1.];
        let over = ink.borrow_mut().sample(*hover, 150., curve, win);
        let active = selected.borrow_mut().sample(self.active, 150., curve, win);
        let alpha = 50. * active + (1. - active) * over * 30.;
        self.content
            .id(self.key)
            .bg(rgba(self.color << 8 | alpha.round() as u32))
            .when_some(self.hint, |d, label| {
                d.tooltip(move |_, cx| cx.new(|_| batch::Hint(label)).into())
            })
            .on_hover(move |over, win, cx| {
                state.update(cx, |s, _| s.0 = *over);
                win.refresh();
            })
    }
}

fn row_actions(c: &Cloud, target: Section, light: bool, cx: &Context<Player>) -> Div {
    use Action::*;
    let actions = row().flex_none().gap(px(2.));
    let add = |key, id: u64, icon, label, action, danger: bool| {
        let disabled = c.writing;
        let content = row()
            .size(px(40.))
            .rounded_full()
            .justify_center()
            .when(danger, |d| {
                d.text_color(rgb(if light { 0xba1a1a } else { 0xffb4ab }))
            })
            .when(!disabled, |d| d.cursor_pointer())
            .opacity(if disabled { 0.38 } else { 1. })
            .child(symbol(icon, 22.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |p, _, _, cx| {
                    cx.stop_propagation();
                    if !disabled {
                        p.act(action, cx)
                    }
                }),
            );
        LibraryItem {
            key: (key, id as usize),
            content,
            active: false,
            color: 0x9999aa,
            hint: Some(label),
        }
    };
    match target {
        Section::Playlist(id) => {
            if let Some(list) = c.lists.iter().find(|l| l.id == id) {
                if list.subscribed {
                    return actions.child(add(
                        "cloud-unsubscribe",
                        id,
                        83,
                        "取消收藏",
                        Manage(Change::Subscribe(id, false)),
                        false,
                    ));
                }
                if list.editable {
                    return actions
                        .child(add(
                            "cloud-rename",
                            id,
                            79,
                            "重命名歌单",
                            Edit(input::Kind::OnlineList(Some(id))),
                            false,
                        ))
                        .child(add(
                            "cloud-delete",
                            id,
                            26,
                            "删除歌单",
                            Manage(Change::Delete(id)),
                            true,
                        ));
                }
            }
        }
        Section::Artist(id) => {
            return actions.child(add(
                "cloud-unfollow",
                id,
                84,
                "取消关注",
                Manage(Change::Unfollow(id)),
                false,
            ));
        }
        _ => {}
    }
    actions.child(symbol(41, 22.).opacity(0.35))
}

impl Cloud {
    pub(in crate::shell) fn confirming_library(&self) -> bool {
        self.library_section() && self.pending.is_some()
    }
    pub(in crate::shell) fn library_section(&self) -> bool {
        matches!(
            self.section,
            None | Some(Section::Saved | Section::Following)
        )
    }
}
impl Player {
    pub(crate) fn cloud_dialog(&mut self, win: &mut Window, cx: &Context<Self>) -> Option<Div> {
        use Action::*;
        let s = self.shell.as_mut()?;
        let c = &mut s.cloud;
        if s.page != Page::Netease {
            c.dialog = None;
            return None;
        }
        let now = Instant::now();
        let (submit, cancel) =
            if matches!(s.field.kind, Some(input::Kind::OnlineList(_))) || c.confirming_library() {
                let (icon, title, description, confirm, submit, cancel) =
                    if let Some(input::Kind::OnlineList(id)) = s.field.kind {
                        let (icon, title, confirm) = if id.is_some() {
                            (79, "重命名歌单", "保存")
                        } else {
                            (21, "新建歌单", "创建")
                        };
                        (icon, title, None, confirm, Submit, Cancel)
                    } else if c.confirming_library() {
                        let op = c.pending?;
                        let (icon, title, name, confirm) = match op {
                            Change::Delete(id) => (26, "删除歌单", c.list_name(id), "删除"),
                            Change::Subscribe(id, false) => {
                                (83, "取消收藏", c.list_name(id), "取消收藏")
                            }
                            Change::Unfollow(id) => (
                                84,
                                "取消关注",
                                c.rows
                                    .iter()
                                    .find(|r| r.target == Some(Section::Artist(id)))?
                                    .name
                                    .clone(),
                                "取消关注",
                            ),
                            _ => return None,
                        };
                        (
                            icon,
                            title,
                            Some(format!("确定要{title}「{name}」吗？")),
                            confirm,
                            Manage(op),
                            Manage(Change::Cancel),
                        )
                    } else {
                        return None;
                    };
                let danger = description.is_some();
                let opened = c
                    .dialog
                    .as_ref()
                    .filter(|v| v.title == title && v.closing.is_none())
                    .map_or(now, |v| v.opened);
                c.dialog = Some(Dialog {
                    opened,
                    closing: None,
                    icon,
                    title,
                    text: description.unwrap_or_else(|| s.field.value.clone()),
                    confirm,
                    danger,
                    valid: danger || Cloud::valid_list_name(&s.field.value),
                });
                (submit, cancel)
            } else {
                c.dialog.as_mut()?.closing.get_or_insert(now);
                (Cancel, Cancel)
            };
        let d = c.dialog.as_ref()?;
        let elapsed = (d.closing.unwrap_or(now) - d.opened).as_secs_f32();
        let exit = d.closing.map_or(0., |at| (now - at).as_secs_f32());
        if exit >= 0.16 {
            c.dialog = None;
            return None;
        }
        if elapsed < 0.32 || d.closing.is_some() {
            win.request_animation_frame()
        }
        let opacity = chrome::ease(elapsed / 0.18, [0., 0., 0.58, 1.])
            * (1. - chrome::ease(exit / 0.14, [0.42, 0., 1., 1.]));
        let offset = 1. - chrome::ease(elapsed / 0.32, [0.2, 0.9, 0.3, 1.05]);
        let scale = 1. - 0.04 * offset - 0.02 * chrome::ease(exit / 0.16, [0.3, 0., 0.8, 0.15]);
        let Dialog {
            icon,
            title,
            confirm,
            danger,
            valid,
            ..
        } = *d;
        let closing = d.closing.is_some();
        let color = if danger {
            if s.state.light { 0xba1a1a } else { 0xffb4ab }
        } else {
            s.state.accent()
        };
        let body = if danger {
            div()
                .opacity(0.8)
                .line_height(px(22.4))
                .child(d.text.clone())
        } else if closing {
            row()
                .rounded_lg()
                .bg(rgba(0x8773ff35))
                .p_2()
                .child(div().w_full().truncate().child(d.text.clone()))
        } else {
            row().child(s.field.view(s.focus.clone(), cx))
        };
        let action = |label: &'static str, op: Action, filled: bool, enabled: bool| {
            row()
                .min_w(px(84.))
                .h(px(36.))
                .px(px(18.))
                .rounded_full()
                .justify_center()
                .font_weight(FontWeight::SEMIBOLD)
                .child(label)
                .bg(rgba(0x90909c26))
                .when(filled, |v| {
                    v.bg(rgb(color)).text_color(rgb(if !danger {
                        appearance::button_colors(cx).1
                    } else if s.state.light {
                        0xffffff
                    } else {
                        0x201829
                    }))
                })
                .opacity(if enabled { 1. } else { 0.4 })
                .when(enabled && !closing, |v| {
                    v.cursor_pointer().hover(|v| v.opacity(0.88)).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| {
                            cx.stop_propagation();
                            p.act(op, cx)
                        }),
                    )
                })
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .size_full()
                .occlude()
                .opacity(opacity)
                .p_6()
                .flex()
                .items_center()
                .justify_center()
                .child(crate::backdrop(0x00000052, 0., 6. * opacity, 1.1))
                .on_any_mouse_down(cx.listener(move |p, _, _, cx| {
                    cx.stop_propagation();
                    if !closing {
                        p.act(cancel, cx)
                    }
                }))
                .child(
                    column()
                        .relative()
                        .top(px(8. * offset))
                        .w(px(420. * scale))
                        .max_w_full()
                        .px(px(22. * scale))
                        .pt(px(22. * scale))
                        .pb(px(18. * scale))
                        .rounded(px(28.))
                        .shadow_lg()
                        .bg(rgb(s.state.card()))
                        .text_color(rgb(if s.state.light { 0x202027 } else { 0xf5f5fa }))
                        .text_size(px(14.))
                        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                        .child(
                            row()
                                .gap(px(10.))
                                .mb(px(10.))
                                .child(
                                    row()
                                        .size(px(34.))
                                        .rounded_lg()
                                        .justify_center()
                                        .bg(rgba(color << 8 | 36))
                                        .text_color(rgb(color))
                                        .child(symbol(icon, 20.)),
                                )
                                .child(
                                    div()
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::BOLD)
                                        .child(title),
                                ),
                        )
                        .child(body)
                        .child(
                            row()
                                .mt(px(20.))
                                .justify_end()
                                .gap_2()
                                .child(action("取消", cancel, false, true))
                                .child(action(confirm, submit, true, valid)),
                        ),
                ),
        )
    }
}
impl Shell {
    pub(in crate::shell) fn cloud_library(&mut self, width: f32, cx: &mut Context<Player>) -> Div {
        use crate::shell::Action::*;
        let c = &self.cloud;
        let mut root = column().flex_1().min_h_0().pt(px(6.)).gap(px(18.));
        if !c.signed_in() {
            let mut empty = column().flex_1().items_center().justify_center().gap_3();
            empty = if let Some(qr) = &c.qr {
                empty
                    .child(img(qr.clone()).size(px(200.)))
                    .child(button("取消", false, Logout, cx))
            } else {
                empty
                    .child(symbol(28, 44.).opacity(0.5))
                    .child("登录网易云音乐后查看歌单、专辑和关注的歌手")
                    .child(
                        button("扫码登录", true, Login, cx)
                            .h(px(40.))
                            .px(px(18.))
                            .font_weight(FontWeight::BOLD),
                    )
            };
            return root.child(empty.when(!c.message.is_empty(), |d| d.child(c.message.clone())));
        }
        let compact = width < 720.;
        let accent = self.state.accent();
        let mut tabs = row()
            .when(compact, |d| d.flex_1())
            .gap(px(2.))
            .rounded_xl()
            .p(px(3.))
            .bg(rgba(0x90909c18));
        for (icon, name, section) in [
            (6, "歌单", None),
            (85, "专辑", Some(Section::Saved)),
            (86, "歌手", Some(Section::Following)),
        ] {
            let active = c.section == section;
            tabs = tabs.child(LibraryItem {
                key: ("cloud-category", icon as usize),
                active,
                color: accent,
                hint: None,
                content: row()
                    .h(px(36.))
                    .px(px(if compact { 6. } else { 14. }))
                    .when(compact, |d| d.flex_1())
                    .justify_center()
                    .gap(px(6.))
                    .rounded_lg()
                    .cursor_pointer()
                    .text_size(px(14.))
                    .when(active, |d| d.font_weight(FontWeight::BOLD))
                    .child(symbol(icon, 18.))
                    .child(preferences::tr(name))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |p, _, _, cx| {
                            if !active {
                                let cloud = &mut p.shell.as_mut().unwrap().cloud;
                                if let Some(section) = section {
                                    cloud.page(section, 0, cx);
                                } else {
                                    cloud.close_playlist();
                                    cloud.notice.clear();
                                }
                                cx.notify();
                            }
                        }),
                    ),
            })
        }
        let editing = self.field.kind == Some(input::Kind::PlaylistFilter);
        let suspended = matches!(self.field.kind, Some(input::Kind::OnlineList(_)))
            .then_some(c.saved_filter.as_ref())
            .flatten();
        let query = editing
            .then_some(&self.field)
            .or(suspended)
            .map(|field| field.value.trim().to_lowercase())
            .unwrap_or_default();
        let search = row()
            .h(px(40.))
            .gap_2()
            .px_3()
            .rounded_xl()
            .bg(rgba(0x9999aa18))
            .child(symbol(27, 19.));
        let search = if editing {
            search
                .child(
                    self.field
                        .view(self.focus.clone(), cx)
                        .bg(gpui::transparent_black())
                        .p_0(),
                )
                .when(!self.field.value.is_empty(), |d| {
                    d.child(
                        row()
                            .size(px(24.))
                            .justify_center()
                            .cursor_pointer()
                            .child(symbol(76, 19.))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|p, _, _, cx| p.act(Cancel, cx)),
                            ),
                    )
                })
        } else if let Some(field) = suspended {
            search.child(div().flex_1().truncate().child(field.value.clone()))
        } else {
            search
                .cursor_text()
                .child(div().opacity(0.65).child(match c.section {
                    Some(Section::Saved) => "搜索专辑",
                    Some(Section::Following) => "搜索歌手",
                    _ => "搜索歌单",
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| p.act(Edit(input::Kind::PlaylistFilter), cx)),
                )
        };
        let actions = row()
            .child(tabs)
            .when(!compact, |d| d.child(div().flex_1()))
            .child(icon_button(8, false, Load(Section::Recent), cx))
            .child(menu::playlist(
                vec![
                    (21, "新建歌单", Edit(input::Kind::OnlineList(None))),
                    (38, "刷新歌单", Manage(Change::Refresh)),
                    (28, "每日推荐", Load(Section::Daily)),
                    (6, "推荐歌单", Load(Section::Discover)),
                    (6, "精品歌单", Load(Section::Featured)),
                    (11, "退出登录", Logout),
                ],
                cx,
            ));
        root = root.child(if compact {
            column().gap_2().child(actions).child(search.w_full())
        } else {
            row()
                .gap_4()
                .child(actions.flex_1())
                .child(search.w(px((width * 0.4).min(320.))))
        });
        if c.writing {
            root = root.child(c.management(cx))
        } else if !c.notice.is_empty() {
            root = root.child(c.notice.clone())
        }
        let playlists = c.section.is_none();
        if !playlists && let Some(at) = c.loading_since {
            return root.child(
                column()
                    .h(px(180.))
                    .items_center()
                    .justify_center()
                    .child(Cloud::spinner(at, accent)),
            );
        }
        if !playlists && (c.offset > 0 || c.rows.len() >= browse::LIMIT as usize) {
            let mut pages = row().justify_center().gap_3();
            if c.offset > 0 {
                pages = pages.child(button("上一页", false, Browse(-1), cx));
            }
            pages = pages.child(format!("第 {} 页", c.offset / browse::LIMIT + 1));
            if c.rows.len() >= browse::LIMIT as usize {
                pages = pages.child(button("下一页", false, Browse(1), cx));
            }
            root = root.child(pages);
        }
        let indices: Vec<usize> = if playlists {
            c.lists
                .iter()
                .enumerate()
                .filter(|(_, v)| query.is_empty() || v.name.to_lowercase().contains(&query))
                .map(|(i, _)| i)
                .collect()
        } else {
            c.rows
                .iter()
                .enumerate()
                .filter(|(_, v)| {
                    query.is_empty()
                        || if c.section == Some(Section::Saved) {
                            format!("{} {}", v.name, v.artist)
                                .to_lowercase()
                                .contains(&query)
                        } else {
                            v.name.to_lowercase().contains(&query)
                        }
                })
                .map(|(i, _)| i)
                .collect()
        };
        if indices.is_empty() {
            let (icon, empty) = match c.section {
                Some(Section::Saved) => (85, "暂无收藏的专辑"),
                Some(Section::Following) => (86, "暂未关注歌手"),
                _ => (6, "暂无歌单"),
            };
            if let Some(section) = c.section
                && c.load_failed
            {
                return root.child(
                    column()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(symbol(icon, 44.).opacity(0.5))
                        .child(c.message.clone())
                        .child(button("重新加载", true, Load(section), cx)),
                );
            }
            return root.child(
                column()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap_3()
                    .opacity(0.65)
                    .child(symbol(icon, 44.))
                    .child(if query.is_empty() {
                        empty
                    } else {
                        "没有匹配的结果"
                    }),
            );
        }
        let light = self.state.light;
        root.child(
            uniform_list(
                ("cloud-library", c.request as usize),
                indices.len(),
                cx.processor(move |p, range: std::ops::Range<usize>, _, cx| {
                    let c = &mut p.shell.as_mut().unwrap().cloud;
                    range
                        .filter_map(|n| {
                            let i = indices[n];
                            let (target, name, subtitle, cover) = if playlists {
                                let list = c.lists.get(i)?;
                                (
                                    Section::Playlist(list.id),
                                    list.name.clone(),
                                    list.count
                                        .map(|n| format!("{n} 首歌曲"))
                                        .unwrap_or_default(),
                                    c.library_art.playlist_art(&list.cover, 52., cx),
                                )
                            } else {
                                let v = c.rows.get(i)?;
                                let artist = matches!(v.target, Some(Section::Artist(_)));
                                let art = c.detail.shaped_art(
                                    v.cover.as_deref(),
                                    52.,
                                    artist,
                                    false,
                                    if artist { 86 } else { 85 },
                                    cx,
                                );
                                (
                                    v.target?,
                                    v.name.clone(),
                                    if artist {
                                        v.count.map(|n| format!("{n} 首歌曲")).unwrap_or_default()
                                    } else {
                                        v.artist.clone()
                                    },
                                    art,
                                )
                            };
                            Some(
                                div().h(px(70.)).child(LibraryItem {
                                    key: match target {
                                        Section::Playlist(id) => ("cloud-list", id as usize),
                                        Section::Artist(id) => ("cloud-artist", id as usize),
                                        _ => ("cloud-album", c.rows[i].id as usize),
                                    },
                                    active: false,
                                    color: 0x9999aa,
                                    hint: None,
                                    content: menu::netease(row(), target, cx)
                                        .h(px(68.))
                                        .gap(px(13.))
                                        .px(px(10.))
                                        .rounded_lg()
                                        .cursor_pointer()
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |p, _, _, cx| p.act(Load(target), cx)),
                                        )
                                        .child(cover)
                                        .child(
                                            column()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_size(px(14.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(name),
                                                )
                                                .when(!subtitle.is_empty(), |d| {
                                                    d.child(
                                                        div()
                                                            .truncate()
                                                            .text_size(px(12.))
                                                            .opacity(0.65)
                                                            .child(subtitle),
                                                    )
                                                }),
                                        )
                                        .child(row_actions(c, target, light, cx)),
                                }),
                            )
                        })
                        .collect()
                }),
            )
            .w_full()
            .flex_1(),
        )
    }
}
