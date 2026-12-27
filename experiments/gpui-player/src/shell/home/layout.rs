use super::*;
use crate::shell::Action::Home;

type Entry = (&'static str, &'static str);
const ROOT: &str = "domestic";
fn defaults(group: &str) -> &'static [Entry] {
    match group {
        "international" => &[
            ("spotlight", "今日精选"),
            BLOCKS[4],
            ("feed", "为你推荐"),
            ("library", "我的音乐"),
        ],
        "spotlight" => &BLOCKS[GUESS..],
        "feed" => &[
            ("track", "歌曲"),
            ("playlist", "歌单"),
            ("album", "专辑"),
            ("artist", "歌手"),
        ],
        ROOT => &[
            ("radar", "雷达"),
            BLOCKS[4],
            ("trending", "热力与榜单"),
            ("recommended", "推荐歌单"),
            ("bilibili", "哔哩哔哩音乐"),
            ("library", "我的音乐"),
        ],
        "radar" => &BLOCKS[..4],
        "trending" => &BLOCKS[5..9],
        "recommended" => &BLOCKS[9..RANK],
        "bilibili" => &BLOCKS[RANK..RECENT],
        "library" => &BLOCKS[RECENT..GUESS],
        _ => &[],
    }
}

#[derive(Default)]
pub(in crate::shell) struct Motion {
    groups: std::collections::BTreeMap<&'static str, [chrome::Transition; 2]>,
    reset: chrome::Transition,
    pub(in crate::shell) reset_open: bool,
}
const CURVE: [f32; 4] = [0.2, 0., 0., 1.];
struct Drag(&'static str, usize, &'static str);
impl Render for Drag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        row()
            .h(px(38.))
            .w(px(220.))
            .rounded_lg()
            .shadow_md()
            .bg(rgb(0x383343))
            .text_color(rgb(0xffffff))
            .child(symbol(34, 20.))
            .child(self.2)
    }
}
impl State {
    pub(in crate::shell) fn mod_sections(&self) -> serde_json::Value {
        self.order(self.root())
            .into_iter()
            .map(|(id, title)| serde_json::json!({"id":id,"title":title,"visible":self.shown(id)}))
            .collect()
    }
    fn root(&self) -> &'static str {
        if self.international {
            "international"
        } else {
            ROOT
        }
    }
    pub(super) fn shown(&self, key: &str) -> bool {
        !self
            .home_hidden
            .iter()
            .any(|v| v == key || (v != ROOT && defaults(v).iter().any(|e| e.0 == key)))
    }
    fn order(&self, group: &str) -> Vec<Entry> {
        let mut list = defaults(group).to_vec();
        if group != "feed"
            && let Some(keys) = self.home_order.get(group)
        {
            list.sort_by_key(|e| keys.iter().position(|v| v == e.0).unwrap_or(usize::MAX));
        }
        list
    }
    pub(super) fn move_section(&mut self, group: &str, from: usize, to: usize) {
        if group == "feed" {
            return;
        }
        let mut list = self.order(group);
        if from >= list.len() || to >= list.len() || from == to {
            return;
        }
        let item = list.remove(from);
        list.insert(to, item);
        if list == defaults(group) {
            self.home_order.remove(group);
        } else {
            self.home_order
                .insert(group.into(), list.iter().map(|e| e.0.into()).collect());
        }
    }
    pub(super) fn feed_order(&self, logged: bool) -> Vec<usize> {
        let mut ids = vec![];
        for (key, _) in self.order(self.root()) {
            if !self.shown(key) {
                continue;
            }
            if key == "feed" {
                ids.push(FEED);
                continue;
            }
            if key == "continue" {
                ids.push(4);
                continue;
            }
            for entry in self.order(key) {
                if self.shown(entry.0)
                    && let Some(i) = BLOCKS.iter().position(|e| *e == entry)
                    && !(self.international && i == FOLDERS)
                    && (logged || !matches!(i, 0 | 1 | 10))
                {
                    ids.push(i)
                }
            }
        }
        ids
    }
    fn layout_rows(
        &self,
        group: &'static str,
        motion: &mut Motion,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Div {
        let mut list = column().flex_none().when(group != self.root(), |d| {
            d.ml(px(14.))
                .border_l_1()
                .border_color(rgba(0x9999aa25))
                .pl(px(10.))
        });
        for (i, (key, name)) in self.order(group).into_iter().enumerate() {
            let test = self.layout_probe && !self.international && key == "continue";
            let open = self.layout_open.contains(key);
            let parent = !defaults(key).is_empty();
            let visible = !self.home_hidden.iter().any(|v| v == key);
            let handle = row()
                .id("layout-handle")
                .relative()
                .size(px(30.))
                .justify_center()
                .cursor_grab()
                .rounded_full()
                .hover(|d| d.bg(rgba(0x9999aa22)))
                .child(symbol(34, 18.))
                .when(test, |d| {
                    d.child(
                        canvas(
                            |_, _, _| (),
                            |b: Bounds<Pixels>, _, _, _| {
                                println!(
                                    "DRAG_READY {} {}",
                                    f32::from(b.origin.x) + 15.,
                                    f32::from(b.origin.y) + 15.
                                );
                            },
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    )
                    .on_mouse_move(|_, _, _| println!("DRAG_HOVER"))
                })
                .on_drag(Drag(group, i, name), |h, _, _, cx| {
                    cx.new(|_| Drag(h.0, h.1, h.2))
                });
            let label = row()
                .flex_1()
                .min_w_0()
                .gap_1()
                .h_full()
                .when(parent, |d| {
                    d.cursor_pointer()
                        .child(symbol(if open { 35 } else { 41 }, 18.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| p.act(Home(Op::Expand(key)), cx)),
                        )
                })
                .when(!parent, |d| d.pl(px(22.)))
                .opacity(if visible { 1. } else { 0.48 })
                .child(div().truncate().child(name));
            let item = row()
                .id(key)
                .flex_none()
                .h(px(38.))
                .gap(px(4.))
                .rounded_lg()
                .hover(|d| d.bg(rgba(0x9999aa14)))
                .text_size(px(14.))
                .when(group != "feed", |d| d.child(handle))
                .child(label)
                .child(
                    icon_button(
                        if visible { 50 } else { 51 },
                        false,
                        Home(Op::Hide(key)),
                        cx,
                    )
                    .when(
                        self.layout_probe && self.international && key == "album",
                        |d| {
                            d.relative()
                                .child(
                                    canvas(
                                        |_, _, _| (),
                                        |b: Bounds<Pixels>, _, _, _| {
                                            println!(
                                                "DRAG_READY {} {}",
                                                f32::from(b.origin.x) + 14.,
                                                f32::from(b.origin.y) + 14.
                                            )
                                        },
                                    )
                                    .absolute()
                                    .inset_0()
                                    .size_full(),
                                )
                                .on_mouse_move(|_, _, _| println!("DRAG_HOVER"))
                        },
                    ),
                )
                .drag_over::<Drag>(move |d, h, _, _| {
                    if h.0 != group || h.1 == i {
                        return d;
                    }
                    let d = d.border_color(rgb(0xac96ff));
                    if h.1 < i {
                        d.border_b(px(2.))
                    } else {
                        d.border_t(px(2.))
                    }
                })
                .on_drop(cx.listener(move |p, h: &Drag, _, cx| {
                    if h.0 == group {
                        p.act(Home(Op::Move(group, h.1, i)), cx)
                    }
                }));
            list = list.child(item);
            if parent {
                let transitions = motion.groups.entry(key).or_default();
                let height = transitions[0].sample(open, 240., CURVE, win);
                let alpha = transitions[1].sample(open, 180., CURVE, win);
                if height > 0. {
                    list = list.child(
                        div()
                            .flex_none()
                            .overflow_hidden()
                            .h(px(38. * defaults(key).len() as f32 * height))
                            .opacity(alpha)
                            .child(self.layout_rows(key, motion, win, cx)),
                    );
                }
            }
        }
        list
    }
    pub(in crate::shell) fn layout_editor(
        &self,
        width: f32,
        motion: &mut Motion,
        win: &mut Window,
        cx: &mut Context<Player>,
    ) -> Div {
        let mut body = self
            .layout_rows(self.root(), motion, win, cx)
            .when(width > 640., |d| d.ml(px(50.)));
        let customized = !self.home_hidden.is_empty() || !self.home_order.is_empty();
        let amount = motion.reset.sample(customized, 220., CURVE, win);
        motion.reset_open = amount == 1.;
        if amount > 0. {
            body = body.child(
                div()
                    .flex_none()
                    .h(px(32. * amount))
                    .overflow_hidden()
                    .opacity(amount)
                    .child(
                        row().pt(px(4.)).child(
                            button("恢复默认", false, Home(Op::ResetLayout), cx)
                                .h(px(28.))
                                .text_size(px(12.)),
                        ),
                    ),
            );
        }
        column()
            .flex_none()
            .gap_2()
            .p_4()
            .rounded(px(16.))
            .border_1()
            .border_color(rgba(0x9999aa22))
            .bg(rgb(if self.light { 0xf7f7fb } else { 0x222228 }))
            .child(
                row().gap(px(14.)).child(symbol(52, 22.)).child(
                    column().flex_1().min_w_0().gap_1().child("首页栏目").child(
                        div()
                            .w_full()
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .opacity(0.7)
                            .child("拖动排序，点眼睛显示或隐藏。展开后可调整子栏目。"),
                    ),
                ),
            )
            .child(body)
    }
}
impl Shell {
    pub(in crate::shell) fn layout_dropped(&self) -> bool {
        self.state.order(ROOT)[0].0 == "continue"
    }
}
impl Player {
    pub(in crate::shell) fn verify_layout(&mut self, cx: &mut Context<Self>) {
        assert!(settings::results("首页 搜索历史").next().unwrap().0 == settings::Tab::Home);
        self.act(Action::Preferences(settings::Tab::Home), cx);
        for op in [
            Op::Move("radar", 1, 0),
            Op::Hide("trending"),
            Op::Hide("personal_radar"),
            Op::History,
        ] {
            self.act(Home(op), cx)
        }
        let s = self.shell.as_mut().unwrap();
        let history = s.state.search_history.clone();
        s.record_search("disabled".into());
        assert_eq!(s.state.search_history, history);
        let saved: State = serde_json::from_slice(&serde_json::to_vec(&s.state).unwrap()).unwrap();
        assert_eq!(
            saved.feed_order(true),
            [1, 0, 3, 4, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19]
        );
        assert_eq!(
            saved.feed_order(false),
            [3, 4, 9, 11, 12, 13, 14, 15, 16, 17, 18, 19]
        );
        self.act(Home(Op::ResetLayout), cx);
        assert_eq!(
            self.shell.as_ref().unwrap().state.feed_order(true),
            (0..GUESS).collect::<Vec<_>>()
        );
        self.act(Home(Op::History), cx);
        self.act(Home(Op::Expand("trending")), cx);
        println!(
            "PASS nested layout, parent and child visibility, history off, JSON reload and reset"
        );
    }
}
