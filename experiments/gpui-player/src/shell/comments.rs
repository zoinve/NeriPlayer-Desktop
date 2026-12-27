use super::*;
use neri_platform::api::{
    bilibili::client::BiliClient, comments::*, netease::client::NeteaseClient,
};
use serde_json::Value;
use std::sync::Arc;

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
}
impl Discussion {
    pub(super) fn close(&mut self) {
        *self = Self {
            generation: self.generation + 1,
            ..Default::default()
        };
    }
    pub(super) fn open(&self) -> bool {
        self.query.is_some()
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
        let mut list = column().gap_4().pb_4();
        if page.items.is_empty() {
            list = list.child("还没有评论")
        }
        for item in &page.items {
            let mut header = row()
                .text_sm()
                .child(item.user_name.clone())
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
            let mut card = column().gap_1().child(header).child(item.content.clone());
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
        column().flex_1().min_h_0().gap_3().child(bar).child(
            div()
                .id(("comments", self.generation as usize))
                .flex_1()
                .overflow_y_scroll()
                .child(list),
        )
    }
}
impl Shell {
    pub(super) fn discussion_track(&mut self, t: TrackInfo, cx: &mut Context<Player>) {
        match t.source {
            neri_model::TrackSource::Bilibili => {
                self.comments.close();
                self.comments.query = Some(Query::new(Target::Video(t.id)));
                self.discussion(Op::Retry, cx);
            }
            neri_model::TrackSource::Netease => {
                if let Ok(id) = t.id.parse() {
                    self.discussion(Op::Song(id), cx)
                }
            }
            _ => {}
        }
    }
    pub(super) fn discussion(&mut self, op: Op, cx: &mut Context<Player>) {
        let d = &mut self.comments;
        if let Op::Song(id) = op {
            d.close();
            d.query = Some(Query::new(Target::Song(id)))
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
                if s.comments.generation != generation {
                    return;
                }
                if s.cloud.epoch != epoch {
                    s.comments.close()
                } else {
                    match result {
                        Ok(page) => s.comments.page = Some(page),
                        Err(e) => s.comments.error = Some(e),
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
