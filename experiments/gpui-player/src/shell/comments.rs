use super::*;
use neri_platform::api::{
    bilibili::client::BiliClient, comments::*, netease::client::NeteaseClient,
};
use serde_json::Value;
use std::{sync::Arc, time::Instant};

const SIZE: u32 = 20;
#[derive(Clone, Copy)]
pub(super) enum Op {
    Track(usize),
    Song(u64),
    Sort(u32),
    Replies(u64),
    Next,
    Previous,
    Back,
    Close,
    Retry,
}
#[derive(Clone)]
enum Target {
    Song(u64),
    Video(String),
}
#[derive(Clone)]
struct Query {
    target: Target,
    sort: u32,
    root: Option<u64>,
    cursors: Vec<Option<String>>,
}
impl Query {
    fn new(target: Target) -> Self {
        Self {
            target,
            sort: 2,
            root: None,
            cursors: vec![None],
        }
    }
    fn cursor(&self) -> Option<&str> {
        self.cursors.last()?.as_deref()
    }
    fn parse(&self, data: &Value) -> CommentPage {
        let mut page = match self.target {
            Target::Video(_) => {
                let total = u64_of(&data["page"]["count"]).unwrap_or_default();
                CommentPage {
                    items: bili_items(data),
                    total,
                    has_more: (self.cursors.len() as u64) * u64::from(SIZE) < total,
                    cursor: None,
                }
            }
            Target::Song(_) => {
                let items = netease_items(data);
                let cursor = if self.root.is_some() {
                    i64_of(&data["time"])
                        .filter(|v| *v > 0)
                        .or_else(|| items.last().map(|x| x.time_ms).filter(|v| *v > 0))
                        .map(|v| v.to_string())
                } else {
                    data["cursor"]
                        .as_str()
                        .map(str::to_owned)
                        .or_else(|| i64_of(&data["cursor"]).map(|v| v.to_string()))
                };
                let valid = (self.root.is_none() && self.sort != 3)
                    || (cursor.as_deref().is_some_and(|v| !v.is_empty())
                        && !self.cursors.contains(&cursor));
                CommentPage {
                    items,
                    total: u64_of(&data["totalCount"]).unwrap_or_default(),
                    has_more: valid && data["hasMore"] == true,
                    cursor,
                }
            }
        };
        let mut ids = HashSet::new();
        page.items.retain(|i| ids.insert(i.id.clone()));
        page.has_more &= !page.items.is_empty();
        page
    }
    async fn fetch(&self, api: Option<Arc<NeteaseClient>>) -> Result<CommentPage, String> {
        let page = self.cursors.len() as u32;
        let error = "无法读取评论，请重试";
        let body = match &self.target {
            Target::Song(id) => {
                let api = match api {
                    Some(a) => a,
                    None => cloud::session()?,
                };
                if let Some(root) = self.root {
                    api.get_song_comment_replies(*id, root, SIZE, self.cursor())
                        .await
                } else {
                    api.get_song_comments(*id, page, SIZE, self.sort, self.cursor())
                        .await
                }
            }
            Target::Video(id) => {
                let api = BiliClient::with_transport(routing::transport("bilibili", 22, |b| b)?);
                let aid = match id.trim_start_matches("av").parse::<u64>() {
                    Ok(n) => n,
                    Err(_) => api.get_video_info(id).await.map_err(|_| error)?.aid,
                };
                if aid == 0 {
                    return Err(error.into());
                }
                if let Some(root) = self.root {
                    api.get_video_comment_replies(aid, root, page, SIZE).await
                } else {
                    api.get_video_comments(aid, page, SIZE, if self.sort == 3 { 0 } else { 1 })
                        .await
                }
            }
        }
        .map_err(|_| error)?;
        if !body["data"].is_object() {
            return Err(error.into());
        }
        Ok(self.parse(&body["data"]))
    }
}
#[derive(Default)]
pub(super) struct Discussion {
    query: Option<Query>,
    page: Option<CommentPage>,
    parent: Option<(Query, CommentPage)>,
    generation: u64,
    error: Option<String>,
    track: String,
    light: bool,
    entered: Option<Instant>,
    leaving: Option<(Instant, f32, f32)>,
    offline: bool,
}
impl Discussion {
    fn reset(&mut self) {
        *self = Self {
            generation: self.generation + 1,
            ..Default::default()
        };
    }
    fn begin(&mut self, target: Target, expanded: bool, light: bool) {
        self.reset();
        self.query = Some(Query::new(target));
        self.light = light;
        self.entered = expanded.then(Instant::now);
    }
    pub(super) fn close(&mut self) {
        if self.entered.is_none() && !self.offline {
            self.reset();
        } else if self.is_open() {
            let (slide, mask) = self.progress();
            // Keep the scroll element's generation stable while sliding out.
            self.leaving = Some((Instant::now(), slide, mask));
        }
    }
    pub(super) fn open(&self) -> bool {
        self.query.is_some()
            && self
                .leaving
                .is_none_or(|(at, _, _)| at.elapsed() < Duration::from_millis(280))
    }
    pub(super) fn is_open(&self) -> bool {
        self.query.is_some() && self.leaving.is_none()
    }
    fn progress(&self) -> (f32, f32) {
        let standard = [0.2, 0., 0., 1.];
        if let Some((at, slide, mask)) = self.leaving {
            let ms = at.elapsed().as_secs_f32() * 1000.;
            return (
                slide * (1. - ease(ms / 220., [0.3, 0., 0.8, 0.15])),
                mask * (1. - ease(ms / 280., standard)),
            );
        }
        let Some(at) = self.entered else {
            return (1., 1.);
        };
        let ms = at.elapsed().as_secs_f32() * 1000.;
        (
            ease(ms / 320., [0.05, 0.7, 0.1, 1.]),
            ease(ms / 280., standard),
        )
    }
    pub(super) fn preview(&mut self) {
        self.begin(Target::Song(0), true, false);
        self.offline = true;
        self.track = "夜行列车 · 海岸线".into();
        let data = serde_json::json!({"totalCount": 5, "comments": [
            {"commentId":1,"user":{"nickname":"山间来信"},"content":"耳机里响起前奏时，列车刚好驶出隧道。窗外整片海都是金色的。","likedCount":1268,"replyCount":0},
            {"commentId":2,"user":{"nickname":"北纬三十度"},"content":"好喜欢第二段里那一点点钢琴声，像雨点落在车窗上。","likedCount":526,"replyCount":0},
            {"commentId":3,"user":{"nickname":"风吹过站台"},"content":"我也是，后来每次坐车都要听一遍。","likedCount":318,"replyCount":0,"beReplied":[{"user":{"nickname":"远方"},"content":"第一次听是在回家的路上。"}]},
            {"commentId":4,"user":{"nickname":"十九点半"},"content":"适合一个人沿着江边慢慢走。","likedCount":207,"replyCount":0},
            {"commentId":5,"user":{"nickname":"岛屿电台"},"content":"最后几秒的环境音太美了。","likedCount":96,"replyCount":0}
        ]});
        self.page = Some(self.query.as_ref().unwrap().parse(&data));
    }
    pub(super) fn overlay(&self, win: &mut Window, cx: &Context<Player>) -> Option<AnyElement> {
        if !self.open() {
            return None;
        }
        let q = self.query.as_ref()?;
        let (slide, mask) = self.progress();
        if self.leaving.is_some() || slide < 1. || mask < 1. {
            win.request_animation_frame();
        }
        let width = (f32::from(win.viewport_size().width) * 0.94).min(460.);
        let (surface, ink) = if self.light {
            (0xfffbff, 0x1e1b22)
        } else {
            (0x232128, 0xe9e5ef)
        };
        let icon = |glyph: u8, op: Op| {
            div()
                .size(px(36.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .hover(|d| d.bg(rgba(0x9888db32)))
                .child(symbol(glyph, 20.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| p.act(Action::Thread(op), cx)),
                )
        };
        let header = row()
            .gap_1()
            .flex_none()
            .pt(px(14.))
            .pl(px(20.))
            .pr(px(12.))
            .pb_1()
            .child(
                div()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if q.root.is_some() { "回复" } else { "评论" }),
            )
            .child(
                div()
                    .flex_1()
                    .pl_2()
                    .text_xs()
                    .opacity(0.7)
                    .when_some(self.page.as_ref(), |d, page| {
                        d.child(format!("共 {} 条", page.total))
                    }),
            )
            .when(
                !self.offline && (self.page.is_some() || self.error.is_some()),
                |d| d.child(icon(38, Op::Retry)),
            )
            .child(icon(76, Op::Close));
        let mut bar = row().gap_2().flex_none().px(px(20.)).pt_3().pb(px(10.));
        if let Some(root) = q.root {
            bar = bar.child(button("返回", false, Action::Thread(Op::Back), cx));
            if let Some(item) = self
                .parent
                .as_ref()
                .and_then(|(_, page)| page.items.iter().find(|i| i.id == root.to_string()))
            {
                bar = bar.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(format!("{}：{}", item.user_name, item.content)),
                );
            }
        } else {
            for (sort, label) in [(2, "最热"), (3, "最新"), (99, "推荐")] {
                if sort == 99 && matches!(q.target, Target::Video(_)) {
                    continue;
                }
                bar = bar.child(
                    button(label, q.sort == sort, Action::Thread(Op::Sort(sort)), cx)
                        .h(px(32.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(rgba(ink << 8 | 0x20)),
                );
            }
        }
        let mut panel = column()
            .absolute()
            .top(px(42.))
            .bottom(px(10.))
            .right(px(10. - (width + 10.) * (1. - slide)))
            .w(px(width))
            .rounded(px(24.))
            .overflow_hidden()
            .shadow_lg()
            .bg(rgb(surface))
            .text_color(rgb(ink))
            .text_size(px(14.))
            .line_height(px(21.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .when(!self.track.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(20.))
                        .flex_none()
                        .text_xs()
                        .opacity(0.7)
                        .truncate()
                        .child(self.track.clone()),
                )
            })
            .child(bar);
        if let Some(page) = &self.page {
            panel = panel.child(self.list(q, page, true, cx));
            if q.cursors.len() > 1 || page.has_more {
                panel = panel.child(
                    row()
                        .flex_none()
                        .justify_center()
                        .py_2()
                        .when(q.cursors.len() > 1, |d| {
                            d.child(button("上一页", false, Action::Thread(Op::Previous), cx))
                        })
                        .child(format!("第 {} 页", q.cursors.len()))
                        .when(page.has_more, |d| {
                            d.child(button("下一页", false, Action::Thread(Op::Next), cx))
                        }),
                );
            }
        } else {
            panel = panel.child(
                column()
                    .items_center()
                    .pt(px(64.))
                    .gap_3()
                    .child(self.error.clone().unwrap_or_else(|| "正在加载评论…".into()))
                    .when(self.error.is_some(), |d| {
                        d.child(button("重试", false, Action::Thread(Op::Retry), cx))
                    }),
            );
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .overflow_hidden()
                .bg(rgba((61. * mask).round() as u32))
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|p, _, _, cx| {
                        cx.stop_propagation();
                        p.act(Action::Thread(Op::Close), cx);
                    }),
                )
                .child(panel)
                .into_any_element(),
        )
    }
    pub(super) fn view(&self, cx: &mut Context<Player>) -> Div {
        let q = self.query.as_ref().unwrap();
        let mut bar = row().child(button("返回", false, Action::Thread(Op::Back), cx));
        if let Some(root) = q.root {
            if let Some(item) = self
                .parent
                .as_ref()
                .and_then(|(_, p)| p.items.iter().find(|x| x.id == root.to_string()))
            {
                bar = bar.child(
                    div()
                        .flex_1()
                        .truncate()
                        .child(format!("{}：{}", item.user_name, item.content)),
                );
            }
        } else {
            for (sort, title) in [(2, "最热"), (3, "最新"), (99, "推荐")] {
                if sort == 99 && matches!(q.target, Target::Video(_)) {
                    continue;
                }
                bar = bar.child(button(
                    title,
                    q.sort == sort,
                    Action::Thread(Op::Sort(sort)),
                    cx,
                ));
            }
        }
        if q.cursors.len() > 1 {
            bar = bar.child(button("上一页", false, Action::Thread(Op::Previous), cx))
        }
        let Some(page) = &self.page else {
            return column()
                .gap_3()
                .child(bar)
                .child(self.error.clone().unwrap_or_else(|| "正在加载评论…".into()))
                .when(self.error.is_some(), |d| {
                    d.child(button("重试", false, Action::Thread(Op::Retry), cx))
                });
        };
        bar = bar.child(format!("{} 条 · 第 {} 页", page.total, q.cursors.len()));
        if page.has_more {
            bar = bar.child(button("下一页", false, Action::Thread(Op::Next), cx))
        }
        column()
            .flex_1()
            .min_h_0()
            .gap_3()
            .child(bar)
            .child(self.list(q, page, false, cx))
    }
    fn list(
        &self,
        q: &Query,
        page: &CommentPage,
        overlay: bool,
        cx: &Context<Player>,
    ) -> Stateful<Div> {
        let mut list = column()
            .gap_4()
            .pb_4()
            .when(overlay, |d| d.px_3().gap(px(10.)));
        if page.items.is_empty() {
            list = list.child("还没有评论")
        }
        for item in &page.items {
            let mut header = row()
                .text_sm()
                .when(overlay, |d| {
                    d.child(
                        div()
                            .size(px(38.))
                            .flex_none()
                            .rounded_full()
                            .bg(rgba(0x9888db38))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(item.user_name.chars().next().unwrap_or('匿').to_string()),
                    )
                })
                .child(
                    div()
                        .when(overlay, |d| {
                            d.flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                        })
                        .child(item.user_name.clone()),
                )
                .child(format!("♥ {}", item.like_count));
            if q.root.is_none() && item.reply_count != Some(0) {
                if let Ok(id) = item.id.parse() {
                    header = header.child(button(
                        item.reply_count
                            .map(|n| format!("查看 {n} 条回复"))
                            .unwrap_or_else(|| "查看回复".into()),
                        false,
                        Action::Thread(Op::Replies(id)),
                        cx,
                    ));
                }
            }
            let mut card = column()
                .gap_1()
                .when(overlay, |d| {
                    d.flex_none()
                        .rounded(px(20.))
                        .px_4()
                        .pt(px(14.))
                        .pb(px(10.))
                        .gap(px(10.))
                        .bg(rgba(if self.light { 0x3425500e } else { 0xffffff0e }))
                })
                .child(header)
                .child(item.content.clone());
            for quote in &item.quotes {
                card = card.child(div().pl_3().opacity(0.7).child(format!(
                    "{}：{}",
                    quote.user_name,
                    quote.content.as_deref().unwrap_or("评论已删除")
                )))
            }
            for preview in item.preview_replies.iter().take(2) {
                card = card.child(
                    div()
                        .pl_3()
                        .text_sm()
                        .child(format!("{}：{}", preview.user_name, preview.content)),
                );
            }
            list = list.child(card);
        }
        div()
            .id((
                if overlay {
                    "player-comments"
                } else {
                    "comments"
                },
                self.generation as usize,
            ))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(list)
    }
}
impl Shell {
    fn discussion_for(&mut self, expanded: bool) -> &mut Discussion {
        if expanded {
            &mut self.player_comments
        } else {
            &mut self.comments
        }
    }
    pub(super) fn discussion_track(&mut self, t: TrackInfo, cx: &mut Context<Player>) {
        let target = match t.source {
            neri_model::TrackSource::Bilibili => Target::Video(t.id),
            neri_model::TrackSource::Netease => {
                let Ok(id) = t.id.parse() else { return };
                Target::Song(id)
            }
            _ => return,
        };
        let (expanded, light) = (self.expanded, self.state.light);
        let d = self.discussion_for(expanded);
        d.begin(target, expanded, light);
        d.track = if t.artist.is_empty() {
            t.title
        } else {
            format!("{} · {}", t.title, t.artist)
        };
        self.discussion(Op::Retry, cx);
    }
    pub(super) fn discussion(&mut self, op: Op, cx: &mut Context<Player>) {
        let (expanded, light) = (self.expanded, self.state.light);
        let d = self.discussion_for(expanded);
        if let Op::Song(id) = op {
            d.begin(Target::Song(id), expanded, light);
        }
        if !d.is_open() {
            return;
        }
        if matches!(op, Op::Close) || (d.offline && matches!(op, Op::Back)) {
            d.close();
            return;
        }
        if d.offline {
            return;
        }
        let Some(q) = &mut d.query else { return };
        match op {
            Op::Back => {
                if let Some((query, page)) = d.parent.take() {
                    d.generation += 1;
                    d.query = Some(query);
                    d.page = Some(page);
                    d.error = None;
                } else {
                    d.close()
                }
                return;
            }
            Op::Sort(sort) => {
                q.sort = sort;
                q.cursors.truncate(1)
            }
            Op::Previous => {
                if q.cursors.len() <= 1 {
                    return;
                }
                q.cursors.pop();
            }
            Op::Next => {
                let Some(p) = d.page.as_ref().filter(|p| p.has_more) else {
                    return;
                };
                q.cursors.push(p.cursor.clone());
            }
            Op::Replies(root) => {
                let Some(p) = d.page.take() else { return };
                d.parent = Some((q.clone(), p));
                q.root = Some(root);
                q.cursors.truncate(1);
            }
            _ => {}
        }
        d.generation += 1;
        d.error = None;
        d.page = None;
        let generation = d.generation;
        let q = q.clone();
        let epoch = self.cloud.epoch;
        let api = self.cloud.session.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { cloud::runtime()?.block_on(q.fetch(api)) })
                .await;
            let _ = this.update(cx, |p, cx| {
                let s = p.shell.as_mut().unwrap();
                let stale = s.cloud.epoch != epoch;
                let d = s.discussion_for(expanded);
                if !d.is_open() || d.generation != generation {
                    return;
                }
                if stale {
                    d.reset()
                } else {
                    match result {
                        Ok(page) => d.page = Some(page),
                        Err(e) => d.error = Some(e),
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }
}
pub(super) fn verify() {
    use serde_json::json;
    let mut q = Query::new(Target::Song(42));
    q.sort = 3;
    let data = json!({"comments":[{"commentId":"91","content":"test","time":12,"beReplied":[{"status":-5,"content":"removed"}]},{"commentId":91}],"hasMore":true,"cursor":88});
    let page = q.parse(&data);
    assert_eq!(page.items.len(), 1);
    assert!(page.items[0].quotes[0].content.is_none());
    assert!(page.has_more);
    q.cursors.push(page.cursor);
    assert!(!q.parse(&data).has_more);
    q.root = Some(91);
    q.cursors.truncate(1);
    let reply = q.parse(&json!({"hasMore":true,"comments":[{"commentId":1,"time":12}]}));
    assert_eq!(reply.cursor.as_deref(), Some("12"));
    let bili=Query::new(Target::Video("av1".into())).parse(&json!({"page":{"count":21},"replies":[{"rpid":2,"member":{"uname":"demo"},"content":{"message":"test"},"replies":[{"rpid":3}]}]}));
    assert!(bili.has_more);
    assert_eq!(bili.items[0].preview_replies.len(), 1);
    println!(
        "PASS native NetEase and Bili comments: quotes, nested replies, deduplication and cursor loop guard"
    );
}
