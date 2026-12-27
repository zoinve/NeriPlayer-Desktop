use super::*;
use neri_common::security;
use neri_model::{ModSongRef, TrackSource};
use neri_platform::api::mod_media;
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, oneshot};

pub(super) struct Secrets;
impl Vault for Secrets {
    fn read(&self, id: &str) -> Result<Option<String>, CallError> {
        if cfg!(debug_assertions) {
            return Err("调试版禁用凭据存储".into());
        }
        security::get_secret(&format!("native-mod-session-{id}"))
            .map_err(|_| "读取模组会话失败".into())
    }
    fn write(&self, id: &str, value: Option<&str>) -> Result<(), CallError> {
        if cfg!(debug_assertions) {
            return Err("调试版禁用凭据存储".into());
        }
        let key = format!("native-mod-session-{id}");
        let ok = match value {
            Some(v) => security::set_secret(&key, v),
            None => security::delete_secret(&key),
        };
        if ok {
            Ok(())
        } else {
            Err("写入模组会话失败".into())
        }
    }
}

pub(super) type Request = (HostRequest, oneshot::Sender<Result<Json, CallError>>);
pub(super) struct Host(pub mpsc::Sender<Request>);
impl ModHost for Host {
    fn supports_audio_listen(&self) -> bool {
        true
    }
    fn changed(&self) {}
    fn request(&self, r: HostRequest) -> Pending<Result<Json, CallError>> {
        let tx = self.0.clone();
        Box::pin(async move {
            let (reply, rx) = oneshot::channel();
            tx.try_send((r, reply))
                .map_err(|_| CallError::new("宿主忙"))?;
            rx.await.map_err(|_| CallError::new("窗口已关闭"))?
        })
    }
}
mod dialog;
pub(in crate::shell) use dialog::probe;
pub(in crate::shell) mod journal;
mod library_io;
pub(super) mod listening;
mod matching;
pub(in crate::shell) mod radio;
mod saved;
pub(super) fn match_cases() -> String {
    let fixture: Value = serde_json::from_str(include_str!("../../../match-cases.json")).unwrap();
    let (query, retry) = matching::queries(&fixture["wanted"]);
    assert_eq!(fixture["query"], query);
    assert_eq!(fixture["fallback"], retry.unwrap());
    fixture["cases"].to_string()
}
mod platform;
pub(super) use dialog::Form as PageForm;
pub(super) struct Fading {
    start: std::time::Instant,
    owner: String,
    form: Box<dialog::Form>,
}
pub(in crate::shell) use dialog::Edit;
enum Decision {
    Files(library_io::Batch),
    Unlike(platform::Unlike),
    Open(String),
    Delete(usize, (String, Vec<String>)),
    Dialog(Box<dialog::Form>),
}
pub(super) struct Question {
    sink: input::Field,
    request: Request,
    decision: Decision,
    permission: Permission,
}
impl Panel {
    pub(in crate::shell) fn question_id(&self) -> Option<u64> {
        if self.question.is_some() {
            Some(self.question_id)
        } else {
            self.editor.as_ref().map(|_| self.question_id | (1 << 62))
        }
    }
    fn allowed(&self, r: &HostRequest, permission: Permission) -> bool {
        self.service
            .as_ref()
            .and_then(|m| m.find(&r.mod_id))
            .is_some_and(|m| m.running() && m.is_granted(permission))
    }
    fn decide(
        &self,
        r: &HostRequest,
        lists: &[(String, Vec<String>)],
    ) -> Result<(Decision, Permission), CallError> {
        let input: Value =
            serde_json::from_str(r.input.get()).map_err(|_| CallError::new("参数错误"))?;
        let (decision, permission) = match r.operation.as_str() {
            "ui.open" => {
                let url = reqwest::Url::parse(input["url"].as_str().unwrap_or_default())
                    .map_err(|_| CallError::new("无效网址"))?;
                if !matches!(url.scheme(), "https" | "http")
                    || !url.username().is_empty()
                    || url.password().is_some()
                    || url.as_str().len() > 256
                {
                    return Err("无法安全展示网址".into());
                }
                (Decision::Open(url.to_string()), Permission::Share)
            }
            "library.delete" => {
                let (i, list) = lists
                    .iter()
                    .enumerate()
                    .find(|(_, l)| list_key(&l.0) == input["id"])
                    .ok_or("无此歌单")?;
                (Decision::Delete(i, list.clone()), Permission::LibraryWrite)
            }
            _ => {
                let target = input["page"].clone();
                let mut form = dialog::Form::read(input, r.operation == "ui.progress")?;
                if !target.is_null() {
                    if r.operation != "ui.dialog"
                        || !self.allowed(r, Permission::Dialog)
                        || self.question.is_some()
                    {
                        return Err("无法打开弹窗".into());
                    }
                    if !self.allowed(r, Permission::Page) {
                        return Err(CallError::denied(Permission::Page));
                    }
                    form.start_page(
                        self.service.clone().unwrap(),
                        r.mod_id.clone(),
                        self.question_id + 1,
                        &target,
                    )?;
                }
                (Decision::Dialog(Box::new(form)), Permission::Dialog)
            }
        };
        if !self.allowed(r, permission) || self.question.is_some() {
            return Err("没有权限或正在等待其他答复".into());
        }
        Ok((decision, permission))
    }
    pub(in crate::shell) fn question_view(
        &self,
        light: bool,
        focus: FocusHandle,
        win: &mut Window,
        cx: &Context<Player>,
    ) -> Option<Div> {
        if self.question.is_none()
            && let Some((_, form)) = &self.editor
        {
            let owner = if self.selected.is_empty() {
                "管理"
            } else {
                &self.selected
            };
            return Some(form.view(
                self.question_id().unwrap(),
                owner,
                light,
                focus,
                false,
                None,
                win,
                cx,
            ));
        }
        if self.question.is_none()
            && let Some(f) = &self.fading
        {
            let t = f.start.elapsed().as_secs_f32() / 0.14;
            if t >= 1. {
                return None;
            }
            win.request_animation_frame();
            return Some(f.form.view(
                self.question_id,
                &f.owner,
                light,
                focus,
                false,
                Some(t),
                win,
                cx,
            ));
        }
        let q = self.question.as_ref()?;
        let (title, message, ok) = match &q.decision {
            Decision::Files(b) => b.prompt(),
            Decision::Unlike(b) => ("取消网易云喜欢？", b.prompt.clone(), "取消喜欢"),
            Decision::Delete(_, l) => (
                "删除本地歌单？",
                format!("{} · {} 首歌曲", l.0, l.1.len()),
                "删除",
            ),
            Decision::Open(url) => (
                "在浏览器中打开？",
                url.as_bytes()
                    .chunks(32)
                    .map(|c| String::from_utf8_lossy(c))
                    .collect::<Vec<_>>()
                    .join("\n"),
                "打开",
            ),
            Decision::Dialog(form) => {
                return Some(form.view(
                    self.question_id,
                    &q.request.0.mod_id,
                    light,
                    focus,
                    matches!(self.step, 40 | 41),
                    None,
                    win,
                    cx,
                ));
            }
        };
        let id = self.question_id;
        let mut yes = button(ok, true, Mod(Op::Answer(id, true)), cx);
        if matches!(self.step, 50 | 51) {
            yes = probe(
                yes,
                true,
                if ok == "删除" { "delete" } else { "start" }.into(),
            )
        }
        if self.step == 35 {
            yes = yes.relative().child(
                canvas(
                    |_, _, _| (),
                    |b: Bounds<Pixels>, _, _, _| {
                        println!(
                            "TINT_READY {} {}",
                            f32::from(b.origin.x) + 20.,
                            f32::from(b.origin.y) + 16.
                        )
                    },
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .size_full()
                .occlude()
                .child(crate::backdrop(0x00000088, 0., 6., 1.1))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    column()
                        .w(px(410.))
                        .max_w_full()
                        .rounded_2xl()
                        .p_5()
                        .gap_3()
                        .bg(rgb(if light { 0xffffff } else { 0x25242c }))
                        .child(
                            div()
                                .text_sm()
                                .truncate()
                                .child(format!("模组 · {}", q.request.0.mod_id)),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .truncate()
                                .child(title.to_string()),
                        )
                        .child(
                            div()
                                .id("mod-question-body")
                                .max_h(px(210.))
                                .overflow_y_scroll()
                                .child(message),
                        )
                        .child(
                            row()
                                .justify_end()
                                .child(button("取消", false, Mod(Op::Answer(id, false)), cx))
                                .child(yes),
                        ),
                ),
        )
    }
}
pub(in crate::shell) fn share(t: &TrackInfo) -> Value {
    if let Some(song) = ModSongRef::from_track_id(&t.id) {
        return json!({"source":song.mod_id,"id":song.song_id,"title":t.title,"artist":t.artist,"album":t.album,"durationMs":t.duration_ms});
    }
    if t.source == TrackSource::Subsonic {
        return json!({"source":"server","id":format!("{:x}",Sha256::digest(t.id.as_bytes())),"title":t.title,"artist":t.artist,"album":t.album,"durationMs":t.duration_ms});
    }
    let id = ModSongRef::from_track_id(&t.id)
        .map(|r| r.song_id)
        .unwrap_or_else(|| {
            if t.source == TrackSource::Local {
                format!("local:{:x}", Sha256::digest(t.url.as_bytes()))
            } else {
                t.id.clone()
            }
        });
    json!({"id":id,"title":t.title,"artist":t.artist,"album":t.album,"durationMs":t.duration_ms,"source":t.source})
}
impl Player {
    pub(super) fn answer_mod(&mut self, id: u64, yes: bool, cx: &mut Context<Self>) {
        let s = self.shell.as_mut().unwrap();
        if s.mods.question_id() != Some(id) {
            return;
        }
        if s.mods.question.is_none() {
            if let Some((command, answer)) = s.mods.finish_editor(yes) {
                s.mods.submit(command, answer, cx);
            }
            cx.notify();
            return;
        }
        let Question {
            request: (r, reply),
            permission,
            decision,
            ..
        } = s.mods.question.take().unwrap();
        cx.notify();
        if reply.is_closed() || !s.mods.allowed(&r, permission) {
            return;
        }
        let answer = match decision {
            Decision::Files(b) => {
                let result = if yes {
                    b.apply(self, cx)
                } else {
                    Err("已取消".into())
                };
                let _ = reply.send(result.map(|v| neri_mod::json::json(&v)));
                return;
            }
            Decision::Unlike(b) => {
                if yes {
                    platform::unlike(self, (r, reply), b, cx)
                } else {
                    let _ = reply.send(Err("已取消".into()));
                }
                return;
            }
            Decision::Open(url) => {
                if yes {
                    cx.open_url(&url)
                }
                json!(yes)
            }
            Decision::Dialog(mut form) => {
                if let Some(p) = &mut form.page {
                    p.finish();
                    if !s.mods.allowed(&r, Permission::Page) {
                        let _ = reply.send(Err(CallError::denied(Permission::Page)));
                        return;
                    }
                }
                let value = if yes { form.answer() } else { Value::Null };
                s.mods.fading = Some(Fading {
                    start: std::time::Instant::now(),
                    owner: r.mod_id.clone(),
                    form,
                });
                value
            }
            Decision::Delete(i, list) => {
                if !yes || s.state.lists.get(i) != Some(&list) {
                    let _ = reply.send(Err("已取消或歌单已更新".into()));
                    return;
                }
                s.state.lists.remove(i);
                s.selected = s.selected.and_then(|n| {
                    if n == i {
                        None
                    } else {
                        Some(n - usize::from(n > i))
                    }
                });
                s.adding = None;
                s.save();
                self.refresh();
                Value::Null
            }
        };
        let _ = reply.send(Ok(neri_mod::json::json(&answer)));
    }
    pub(in crate::shell) fn mod_requests(&mut self, cx: &mut Context<Self>) {
        radio::tick(self, cx);
        listening::tick(self);
        if let Some(s) = self.shell.as_mut() {
            if s.mods
                .fading
                .as_ref()
                .is_some_and(|f| f.start.elapsed() >= Duration::from_millis(140))
            {
                s.mods.fading = None;
                cx.notify()
            }
            if s.mods.question.as_ref().is_some_and(|q| {
                q.request.1.is_closed() || !s.mods.allowed(&q.request.0, q.permission)
                || matches!(&q.decision,Decision::Dialog(f) if f.page.is_some()&&!s.mods.allowed(&q.request.0,Permission::Page))
            }) {
                let q=s.mods.question.take().unwrap();
                drop(q.decision);
                let _=q.request.1.send(Err("弹窗已失效或权限已撤销".into()));
                cx.notify()
            }else if let Some(q)=&mut s.mods.question&&let Decision::Dialog(f)=&mut q.decision&&f.poll_page(){
                s.mods.question_id+=1;
                cx.notify()
            }
            if s.mods.stack.iter().any(|v| v.controls.is_some())
                && !s
                    .mods
                    .service
                    .as_ref()
                    .and_then(|m| m.find(&s.mods.selected))
                    .is_some_and(|m| m.running() && m.is_granted(Permission::Page))
            {
                s.mods.leave();
                s.mods.error = "页面授权已失效".into();
                cx.notify()
            } else if let Some(f) = s.mods.stack.last_mut().and_then(|v| v.controls.as_mut())
                && f.poll_page()
            {
                cx.notify()
            }
            if s.page == Page::Settings && s.settings.tab == settings::Tab::Mods {
                s.mods.load_detail(cx);
                s.mods.poll_code(cx)
            } else {
                s.mods.auth = None
            }
        }
        for _ in 0..8 {
            let Some((r, reply)) = self
                .shell
                .as_mut()
                .and_then(|s| s.mods.requests.as_mut()?.try_recv().ok())
            else {
                break;
            };
            if !reply.is_closed() {
                if r.operation.starts_with("downloads.") {
                    library_io::handle(self.shell.as_mut().unwrap(), (r, reply));
                    cx.notify();
                    continue;
                }
                if r.operation == "songs.closest" {
                    runtime().spawn_blocking(move || {
                        if reply.is_closed() {
                            return;
                        }
                        let input: Value = serde_json::from_str(r.input.get()).unwrap_or_default();
                        let candidates = input["candidates"]
                            .as_array()
                            .map(Vec::as_slice)
                            .unwrap_or_default();
                        let result = matching::closest(
                            &input["song"],
                            &candidates[..candidates.len().min(200)],
                        );
                        let _ = reply.send(
                            result
                                .map(|v| neri_mod::json::json(&v))
                                .map_err(|e| CallError::new(&e)),
                        );
                    });
                    continue;
                }
                if r.operation.starts_with("platform.")
                    || (r.operation == "library.save"
                        && serde_json::from_str::<Value>(r.input.get()).unwrap_or_default()["kind"]
                            != "artist")
                {
                    platform::handle(self, (r, reply), cx);
                    continue;
                }
                if matches!(
                    r.operation.as_str(),
                    "ui.open" | "ui.dialog" | "ui.progress" | "library.delete"
                ) {
                    let s = self.shell.as_mut().unwrap();
                    match s.mods.decide(&r, &s.state.lists) {
                        Ok((decision, permission)) => {
                            s.mods.fading = None;
                            s.mods.question_id += 1;
                            s.mods.question = Some(Question {
                                sink: Default::default(),
                                request: (r, reply),
                                decision,
                                permission,
                            });
                        }
                        Err(e) => {
                            let _ = reply.send(Err(e));
                        }
                    }
                    cx.notify();
                    continue;
                }
                let _ = reply.send(self.mod_request(r, cx).map(|v| neri_mod::json::json(&v)));
                cx.notify();
            }
        }
    }
    fn mod_request(&mut self, r: HostRequest, cx: &mut Context<Self>) -> Result<Value, CallError> {
        let s = self.shell.as_mut().unwrap();
        let op = r.operation.as_str();
        if op.starts_with("history.") {
            if !s.mods.allowed(&r, Permission::HistoryRead) {
                return Err(CallError::denied(Permission::HistoryRead));
            }
            s.flush_meter(false, false);
            return s.state.journal.query(
                op,
                &serde_json::from_str(r.input.get()).unwrap_or_default(),
                &r.mod_id,
            );
        }
        if matches!(
            op,
            "player.radio" | "player.startRadio" | "player.stopRadio"
        ) {
            return radio::request(s, &r);
        }
        if matches!(
            op,
            "library.saved"
                | "library.isSaved"
                | "library.savedSongs"
                | "library.save"
                | "library.unsave"
        ) {
            return saved::handle(s, &r, None);
        }
        if op == "ui.progress.update" {
            return s.mods.update_progress(&r);
        }
        if op == "ui.show" {
            if !s
                .mods
                .service
                .as_ref()
                .and_then(|m| m.find(&r.mod_id))
                .is_some_and(|m| m.running())
            {
                return Err("模组已停用".into());
            }
            let input: Value =
                serde_json::from_str(r.input.get()).map_err(|_| CallError::new("参数错误"))?;
            match input["page"].as_str() {
                Some("queue") => {
                    if !s.queue_panel.is_open() {
                        self.act(Action::ToggleQueue, cx)
                    }
                }
                Some("lyrics" | "cover" | "player") if self.audio.is_some() => s.expanded = true,
                _ => return Err("播放页面不可用".into()),
            }
            return Ok(Value::Null);
        }
        let perm = match op {
            "ui.openPage" | "page.show" | "page.update" | "page.back" => Permission::Page,
            "ui.toast" | "ui.snackbar" => Permission::Toast,
            "ui.copy" | "ui.share" => Permission::Share,
            "player.current" | "player.queue" | "player.lyrics" => Permission::PlayerRead,
            "audio.listenState" => Permission::AudioRead,
            "ui.homeSections" => Permission::Home,
            "player.volume" | "player.setVolume" => Permission::Volume,
            "library.playlists" | "library.songs" | "library.isFavorite" => Permission::LibraryRead,
            "library.create"
            | "library.add"
            | "library.remove"
            | "library.reorder"
            | "library.rename"
            | "library.setFavorite" => Permission::LibraryWrite,
            "player.repeat" | "player.shuffle" | "player.speed" | "player.skipTo"
            | "player.playSongs" | "player.enqueue" | "player.play" | "player.pause"
            | "player.toggle" | "player.previous" | "player.next" | "player.seek" => {
                Permission::PlayerControl
            }
            _ => return Err("宿主不支持此操作".into()),
        };
        if !s
            .mods
            .service
            .as_ref()
            .and_then(|m| m.find(&r.mod_id))
            .is_some_and(|m| m.running() && m.is_granted(perm))
        {
            return Err("模组未授权".into());
        }
        if matches!(perm, Permission::PlayerControl)
            && (s.room.connected() || s.lan.active() || s.resolving)
        {
            return Err("当前不可控制播放".into());
        }
        let input: Value =
            serde_json::from_str(r.input.get()).map_err(|_| CallError::new("参数错误"))?;
        if perm == Permission::Page {
            let m = &mut s.mods;
            if op != "ui.openPage"
                && let Some(q) = &m.question
                && let Decision::Dialog(f) = &q.decision
                && f.matches_view(&input)
            {
                if q.request.1.is_closed()
                    || r.mod_id != q.request.0.mod_id
                    || !m.allowed(&r, Permission::Dialog)
                {
                    return Err("弹窗页面不可用".into());
                }
                let Decision::Dialog(f) = &mut m.question.as_mut().unwrap().decision else {
                    unreachable!()
                };
                if op == "page.back" {
                    f.back = Some(input["answer"].clone());
                    let id = m.question_id;
                    self.answer_mod(id, true, cx);
                } else {
                    f.refresh_page(&input, op == "page.show")?;
                    m.question_id += 1;
                }
                return Ok(Value::Null);
            }
            if m.selected != r.mod_id {
                return Err("非当前模组".into());
            }
            if op == "ui.openPage" {
                if m.busy || m.stack.len() >= 32 || r.input.get().len() > 8000 {
                    return Err("无法打开此页面".into());
                }
                let mut v = link(&json!({"open":input}), "").ok_or("页面不存在")?;
                if v.route() == Page::ModPage {
                    let installed = m
                        .service
                        .as_ref()
                        .and_then(|svc| svc.find(&r.mod_id))
                        .ok_or("模组未安装")?;
                    let page = installed
                        .contributions
                        .pages
                        .iter()
                        .find(|p| v.args["page"] == p.id)
                        .ok_or("未注册页面")?;
                    v.title = page.title.clone()
                }
                self.visit_mod(v, cx);
                return Ok(Value::Null);
            }
            let v = m
                .stack
                .iter_mut()
                .find(|v| v.route() == Page::ModPage && v.args["view"] == input["view"])
                .ok_or("页面已关闭")?;
            if op == "page.back" {
                if m.busy
                    || s.page != Page::ModPage
                    || m.stack
                        .last()
                        .is_none_or(|top| top.args["view"] != input["view"])
                {
                    return Err("页面不在前台".into());
                }
                self.act(Mod(Op::Back), cx);
                return Ok(Value::Null);
            }
            let rev = input["revision"].as_u64().ok_or("页面版本错误")?;
            let current = v.args["revision"].as_u64().unwrap_or_default();
            let form = v.controls.as_mut().ok_or("页面未就绪")?;
            form.refresh_page(&input, op == "page.show")?;
            m.page_epoch += 1;
            if op == "page.show" && rev > current {
                if let Some(title) = input["title"].as_str() {
                    v.title = title.into()
                }
                v.args["revision"] = json!(rev);
                v.body = input;
            } else if op == "page.update" && rev == current {
                v.body["blocks"] = form.roots();
            }
            return Ok(Value::Null);
        }
        let audio = self.audio.as_ref();
        let playing = audio.is_some_and(|a| a.engine.is_playing);
        let resolve = |item: &Value| {
            s.tracks
                .iter()
                .chain(audio.into_iter().flat_map(|a| a.queue.tracks.iter()))
                .find(|t| {
                    let id = item.get("id").unwrap_or(item);
                    if t.source == TrackSource::Mod
                        && !ModSongRef::from_track_id(&t.id)
                            .is_some_and(|song| song.mod_id == r.mod_id)
                    {
                        return false;
                    }
                    let shown = share(t);
                    shown["id"] == *id
                        && (item["source"].is_null() || item["source"] == shown["source"])
                })
                .cloned()
        };
        let songs = || {
            input["songs"]
                .as_array()
                .into_iter()
                .flatten()
                .take(500)
                .filter_map(resolve)
                .collect::<Vec<_>>()
        };
        match op {
            "ui.homeSections"=>return Ok(s.state.mod_sections()),
            "audio.listenState"=>return Ok(listening::state(&s.mods,&r.mod_id,&input,playing && !s.resolving)),
            "player.lyrics"=>{
                let Some(a)=audio else{return Ok(Value::Null)};
                let [lyric,translated,romanized]=[0,1,2].map(|track|{
                    let lines=a.lyrics.lines.iter().filter_map(|l|{
                        let v=match track{0=>&l.text,1=>l.translation.as_ref()?,_=>l.roman.as_ref()?};
                        let ms=l.start_ms;
                        (!v.trim().is_empty()).then(||format!("[{:02}:{:02}.{:03}]{v}",ms/60000,ms/1000%60,ms%1000))
                    }).collect::<Vec<_>>();
                    (!lines.is_empty()).then(||lines.join("\n"))
                });
                return Ok(json!({"lyric":lyric,"translated":translated,"romanized":romanized}))
            }
            "player.volume"=>return Ok(json!(s.state.volume as f64/100.)),
            "player.setVolume"=>{
                if s.lan.active(){return Err("局域网播放中".into())}
                let value=input["value"].as_f64().filter(|v|(0.0..=1.).contains(v)).ok_or("无效音量")?;
                let recent=s.mods.changes.entry(r.mod_id.clone()).or_default();
                recent.retain(|t|t.elapsed()<Duration::from_secs(1));
                if recent.len()>=10{return Err("调节过快".into())}
                recent.push(std::time::Instant::now());
                let current=s.state.volume as i16;
                let mut delta=(value*100.).round() as i16-current;
                if delta>0{
                    if s.mods.raised.is_some_and(|t|t.elapsed()<Duration::from_secs(1)){delta=0}
                    else{s.mods.raised=Some(std::time::Instant::now());delta=delta.min(10)}
                }
                if delta!=0{self.act(Action::Volume(delta),cx)}
                return Ok(json!((current+delta) as f64/100.))
            }
            "player.speed"=>{
                let speed=input["speed"].as_f64().filter(|v|(0.5..=2.).contains(v)).ok_or("超出原生播放器倍速范围")?;
                let delta=(speed*100.).round() as i16-s.state.speed as i16;
                self.act(Action::Speed(delta),cx)
            }
            "player.repeat"=>{
                let mode=match input["mode"].as_str(){Some("off")=>RepeatMode::Off,Some("all")=>RepeatMode::All,Some("one")=>RepeatMode::One,_=>return Err("无效循环模式".into())};
                if let Some(a)=&mut self.audio{a.queue.repeat_mode=mode}
            }
            "player.shuffle"=>{
                let flag=input["enabled"].as_bool().ok_or("无效随机模式")?;
                if audio.is_some_and(|a|a.queue.shuffle!=flag){self.act(Action::Shuffle,cx)}
            }
            "player.skipTo"=>{
                let a=audio.ok_or("空队列")?;
                let index=input["index"].as_u64().filter(|i|*i<a.queue.tracks.len() as u64).ok_or("无效序号")?;
                self.play_set(a.queue.tracks.clone(),index as usize,false,cx)
            }
            "player.playSongs"|"player.enqueue"=>{
                let tracks=songs();let count=tracks.len();
                if count==0{return Err("没有可识别的歌曲".into())}
                if op=="player.enqueue"{
                    let next=input["next"].as_bool().ok_or("无效位置")?;
                    if let Some(a)=&mut self.audio{a.queue.enqueue_group(tracks,next);self.refresh();self.checkpoint(true)}
                    else{self.play_set(tracks,0,false,cx)}
                    return Ok(json!(count))
                }
                let before=input["index"].as_u64().unwrap_or(0).min(500) as usize;
                let index=input["songs"].as_array().unwrap().iter().take(before).filter_map(resolve).count().min(count-1);
                self.play_set(tracks,index,false,cx)
            }
            "library.isFavorite"|"library.setFavorite"=>{
                let t=resolve(&input["song"]).ok_or("未知歌曲")?;
                if op=="library.isFavorite"{return Ok(json!(s.state.favorites.contains(&t.url)))}
                if input["favorite"].as_bool().ok_or("缺少收藏状态")?{s.state.favorites.insert(t.url);}
                else{s.state.favorites.remove(&t.url);}
                s.save();self.refresh()
            }
            "library.playlists"=>return Ok(Value::Array(s.state.lists.iter().map(|(name,urls)|json!({"id":list_key(name),"title":name,"songCount":urls.len(),"favorites":false})).collect())),
            "library.songs"=>{
                let (_,urls)=s.state.lists.iter().find(|(name,_)|list_key(name)==input["id"]).ok_or("无此歌单")?;
                return Ok(Value::Array(urls.iter().filter_map(|url|s.tracks.iter().find(|t|t.url==*url).map(share)).collect()))
            }
            "library.create"|"library.rename"|"library.add"|"library.remove"|"library.reorder"=>{
                let urls=songs().into_iter().map(|t|t.url).collect::<Vec<_>>();
                let result=edit_list(&mut s.state.lists,op,&input,urls)?;
                s.save();self.refresh();return Ok(result)
            }
            "ui.copy"|"ui.share"=>{
                let value=input["text"].as_str().filter(|v|v.len()<=65536).ok_or("无效文本")?;
                cx.write_to_clipboard(ClipboardItem::new_string(value.to_owned()));
                s.status=format!("{} · 已复制到剪贴板",r.mod_name);
            }
            "ui.toast" | "ui.snackbar" => {
                s.status = format!(
                    "{} · {}",
                    r.mod_name,
                    text(&input, &["message"])
                        .chars()
                        .take(300)
                        .collect::<String>()
                );
                if op=="ui.snackbar"{return Ok(json!("dismissed"))}
            }
            "player.current" => {
                return Ok(
                    json!({"song":audio.and_then(|a|a.queue.current()).map(share),"playing":playing,"positionMs":audio.map_or(0,|a|a.engine.position_ms()),"durationMs":audio.map_or(0,|a|a.engine.duration_ms),"repeat":audio.map(|a|a.queue.repeat_mode),"shuffle":audio.is_some_and(|a|a.queue.shuffle),"speed":s.state.speed as f64/100.}),
                );
            }
            "player.queue" => {
                return Ok(
                    json!({"items":audio.map(|a|a.queue.tracks.iter().map(share).collect::<Vec<_>>()).unwrap_or_default(),"index":audio.and_then(|a|a.queue.current_index).map_or(-1,|i|i as i64)}),
                );
            }
            "player.next" | "player.previous" => self.step_queue(op == "player.next", cx),
            "player.seek" => {
                if let Some(a) = &mut self.audio {
                    a.seek(
                        input["positionMs"]
                            .as_u64()
                            .ok_or("无效位置")?
                            .min(a.engine.duration_ms),
                    )
                }
            }
            "player.toggle"|"player.play"|"player.pause" => {
                if op == "player.toggle" || (op == "player.pause") == playing {
                    self.act(Action::Toggle, cx)
                }
            }
            _=>return Err("未知操作".into()),
        }
        Ok(Value::Null)
    }
    pub(in crate::shell) fn mod_login(&mut self, i: usize, value: String, cx: &mut Context<Self>) {
        let panel = &mut self.shell.as_mut().unwrap().mods;
        let Some((id, fields, mut values)) = panel.form.take() else {
            return;
        };
        if panel.selected != id || panel.busy {
            return;
        }
        if let Some((key, _)) = fields.get(i) {
            values.insert(key.clone(), value);
        }
        if i + 1 < fields.len() {
            panel.form = Some((id, fields, values));
            self.act(Action::Edit(input::Kind::ModLogin(i + 1)), cx);
            return;
        }
        let service = panel.service.clone().unwrap();
        panel.work(
            async move {
                if !service
                    .find(&id)
                    .is_some_and(|v| v.running() && v.is_granted(Permission::Account))
                {
                    return Err("账号权限已撤销".into());
                }
                service
                    .login(&id, &values, vec![])
                    .await
                    .map_err(|_| "模组登录失败".to_string())
            },
            |_, _| {},
            cx,
        )
    }
}
fn list_key(name: &str) -> String {
    format!("{:x}", Sha256::digest(name.as_bytes()))
}
fn edit_list(
    lists: &mut Vec<(String, Vec<String>)>,
    op: &str,
    input: &Value,
    mut urls: Vec<String>,
) -> Result<Value, CallError> {
    let mut seen = HashSet::new();
    urls.retain(|u| seen.insert(u.clone()));
    let name = text(input, &["title"]);
    if matches!(op, "library.create" | "library.rename")
        && (name.trim().is_empty()
            || name.chars().count() > 100
            || lists.iter().any(|(n, _)| *n == name))
    {
        return Err("歌单名称为空、重复或过长".into());
    }
    if op == "library.create" {
        if input["songs"].as_array().is_some_and(|a| !a.is_empty()) && urls.is_empty() {
            return Err("歌曲未找到".into());
        }
        let id = list_key(&name);
        lists.push((name, urls));
        return Ok(json!(id));
    }
    let (title, items) = lists
        .iter_mut()
        .find(|(name, _)| list_key(name) == input["id"])
        .ok_or("无此歌单")?;
    match op {
        "library.rename" => {
            *title = name;
            return Ok(json!(title));
        }
        "library.add" => {
            urls.retain(|u| !items.contains(u));
            let n = urls.len();
            items.extend(urls);
            return Ok(json!(n));
        }
        "library.remove" => items.retain(|u| !seen.contains(u)),
        "library.reorder" => {
            urls.retain(|u| items.contains(u));
            if urls.is_empty() {
                return Err("歌曲未找到".into());
            }
            items.retain(|u| !seen.contains(u));
            urls.append(items);
            *items = urls
        }
        _ => return Err("未知操作".into()),
    }
    Ok(Value::Null)
}
impl Panel {
    pub(in crate::shell) fn login_label(&self, i: usize) -> String {
        self.form
            .as_ref()
            .and_then(|(_, fields, _)| fields.get(i))
            .map(|(_, label)| format!("模组登录 · {label}"))
            .unwrap_or_default()
    }
    pub(super) fn songs(&self) -> impl Iterator<Item = (usize, TrackInfo)> + '_ {
        self.stack
            .last()
            .and_then(|v| {
                v.body["items"]
                    .as_array()
                    .or_else(|| v.body["songs"].as_array())
            })
            .into_iter()
            .flatten()
            .take(500)
            .enumerate()
            .filter_map(|(i, item)| {
                let song_id = match &item["id"] {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => return None,
                };
                let song = ModSongRef {
                    mod_id: self.selected.clone(),
                    song_id,
                };
                let title = text(item, &["title", "name"]);
                if title.is_empty() || ModSongRef::from_track_id(&song.track_id()).is_none() {
                    return None;
                }
                Some((
                    i,
                    TrackInfo {
                        id: song.track_id(),
                        url: song.media_uri(),
                        source: TrackSource::Mod,
                        title,
                        artist: text(item, &["artist"]),
                        album: text(item, &["album"]),
                        duration_ms: item["durationMs"].as_u64().unwrap_or(0),
                        cover_url: None,
                        added_at: 0,
                        sync_payload: None,
                        playlist_key: None,
                    },
                ))
            })
    }
}
pub(super) struct Media(pub(super) std::sync::Weak<Mods>);
fn source_enabled(service: &Mods, id: &str) -> bool {
    service.find(id).is_some_and(|v| {
        v.running()
            && v.is_granted(Permission::Source)
            && v.is_granted(Permission::Network)
            && v.contributions
                .source
                .is_some_and(|s| s.methods.iter().any(|k| k == "url"))
    })
}
fn validate_media(service: &Mods, id: &str, url: &reqwest::Url) -> Result<bool, String> {
    if !source_enabled(service, id)
        || !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url
            .host_str()
            .is_none_or(|h| h.trim_end_matches('.').ends_with(".invalid"))
    {
        return Err("音源地址未授权".into());
    }
    service
        .admits(id, url, true)
        .map_err(|_| "模组网络访问受限".into())
}
impl mod_media::MediaGate for Media {
    fn client(
        &self,
        id: &str,
        url: &reqwest::Url,
        _moved: bool,
    ) -> Result<reqwest::Client, String> {
        let service = self.0.upgrade().ok_or("模组已关闭")?;
        Bridge.client(validate_media(&service, id, url)?)
    }
}
pub(in crate::shell) fn stream(
    service: Arc<Mods>,
    track: &TrackInfo,
) -> Result<(reqwest::Client, Vec<String>), String> {
    source_stream(service, track, "play")
}
pub(in crate::shell) fn download_stream(
    service: Arc<Mods>,
    track: &TrackInfo,
) -> Result<(reqwest::Client, Vec<String>), String> {
    source_stream(service, track, "download")
}
pub(in crate::shell) fn download_finished(service: &Mods, t: &TrackInfo) {
    service.emit(
        "download.finished",
        neri_mod::json::json(&json!({"song":share(t)})),
    )
}
fn source_stream(
    service: Arc<Mods>,
    track: &TrackInfo,
    reason: &str,
) -> Result<(reqwest::Client, Vec<String>), String> {
    let song = ModSongRef::from_track_id(&track.id)
        .filter(|r| r.media_uri() == track.url)
        .ok_or("无效模组曲目")?;
    let id = &song.mod_id;
    if !source_enabled(&service, id) {
        return Err("模组音源未启用或缺少网络授权".into());
    }
    let installed = service.find(id);
    let quality = manage::stream_quality(installed.as_ref(), reason);
    let args = json!({"song":share(track),"quality":quality,"reason":reason,"network":"wifi","rejected":null});
    let answer = runtime()
        .block_on(service.call(
            id,
            "source.url",
            &neri_mod::json::json(&args),
            Duration::from_secs(20),
            true,
        ))
        .map_err(|_| "模组解析失败")?;
    let data: Value = serde_json::from_str(answer.get()).map_err(|_| "模组返回格式错误")?;
    let headers = data["headers"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, v)| Some((name.clone(), v.as_str()?.to_owned())))
        .collect();
    let mut seen = HashSet::new();
    let mut urls = vec![];
    let mut local = false;
    let playlist = data["mimeType"]
        .as_str()
        .is_some_and(|m| m.to_ascii_lowercase().contains("mpegurl"));
    for raw in std::iter::once(&data["url"])
        .chain(data["urls"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .map(|s| s.trim().split('#').next().unwrap_or_default())
        .filter(|s| !s.is_empty() && seen.insert(*s))
        .take(16)
    {
        let url = reqwest::Url::parse(raw).map_err(|_| "无效音源")?;
        if !service.allows_url(id, url.as_str()) {
            return Err("音源地址未授权".into());
        }
        local = validate_media(&service, id, &url)?;
        if !playlist && !url.path().to_ascii_lowercase().ends_with(".m3u8") {
            urls.push(url)
        }
    }
    if urls.is_empty() {
        return Err("模组未提供可用音频地址".into());
    }
    Ok((
        Bridge.client(local)?,
        urls.iter()
            .map(|url| mod_media::mark_stream(url.as_str(), id, &headers))
            .collect(),
    ))
}
