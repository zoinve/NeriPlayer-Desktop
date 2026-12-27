use super::*;
use neri_listentogether::protocol::*;
use neri_listentogether::session::{LtSession, LtSessionUpdate};
use neri_listentogether::ws_client::{LtWsClient, LtWsHandshake};
use neri_playback::queue::PlayQueue;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep_until};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(super) enum Op {
    Invite,
    Connect(bool),
    Leave,
    Control(&'static str),
    Follow,
}
pub(super) struct Room {
    pub fields: [String; 4],
    invite: Option<String>,
    epoch: u64,
    commands: Option<async_channel::Sender<Value>>,
    state: Option<LtRoomState>,
    message: String,
    follow: bool,
    anchor: (u64, Instant),
    pending: Option<(u64, String, bool)>,
    owner: bool,
}
impl Default for Room {
    fn default() -> Self {
        Self {
            fields: [
                "https://neriplayer.hancat.work".into(),
                "NeriPlayer".into(),
                String::new(),
                String::new(),
            ],
            epoch: 0,
            invite: None,
            commands: None,
            state: None,
            message: String::new(),
            follow: false,
            anchor: (0, Instant::now()),
            pending: None,
            owner: false,
        }
    }
}
fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
pub(super) fn endpoint(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    if (url.scheme() != "https"
        && !(url.scheme() == "http"
            && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(url.as_str().trim_end_matches('/').into())
}
// Share identities only. Never forward local paths, signed URLs or server credentials.
fn share(t: &TrackInfo) -> Option<LtTrack> {
    let (source, id) = t.url.split_once(':')?;
    let channel = match (&t.source, source) {
        (neri_model::TrackSource::Netease, "netease") => "netease",
        (neri_model::TrackSource::Bilibili, "bilibili") => "bilibili",
        (neri_model::TrackSource::Youtube, "youtube") => "youtubeMusic",
        _ => return None,
    };
    let (audio, cid) = if channel == "bilibili" {
        id.split_once(':').map_or(
            (
                id,
                t.album
                    .strip_prefix("Bilibili|")
                    .filter(|v| v.parse::<u64>().is_ok()),
            ),
            |(a, b)| (a, Some(b)),
        )
    } else {
        (id, None)
    };
    if !valid_id(audio) || cid.is_some_and(|s| !valid_id(s)) {
        return None;
    }
    Some(LtTrack {
        stable_key: format!(
            "{channel}:{audio}{}",
            cid.map(|v| format!(":{v}")).unwrap_or_default()
        ),
        channel_id: channel.into(),
        audio_id: audio.into(),
        sub_audio_id: cid.map(String::from),
        playlist_context_id: None,
        media_uri: None,
        stream_url: None,
        stream_urls: vec![],
        name: t.title.clone(),
        artist: t.artist.clone(),
        album: Some(t.album.clone()),
        duration_ms: t.duration_ms,
        cover_url: None,
    })
}
fn snapshot(a: Option<&Audio>) -> LtInitialSnapshot {
    let queue: Vec<_> = a
        .into_iter()
        .flat_map(|a| &a.queue.tracks)
        .filter_map(share)
        .take(500)
        .collect();
    let track = a.and_then(|a| a.queue.current()).and_then(share);
    let index = a
        .map(|a| {
            a.queue
                .tracks
                .iter()
                .take(a.queue.current_index.unwrap_or(0))
                .filter_map(share)
                .count()
        })
        .unwrap_or(0);
    let matched = track.is_some() && index < queue.len();
    LtInitialSnapshot {
        current_index: if matched { index as i32 } else { 0 },
        track: if matched {
            track
        } else {
            queue.first().cloned()
        },
        queue,
        settings: LtRoomSettings {
            share_audio_links: false,
            ..Default::default()
        },
        is_playing: matched && a.is_some_and(|a| a.engine.is_playing),
        position_ms: if matched {
            a.unwrap().engine.position_ms() as i64
        } else {
            0
        },
        repeat_mode: 0,
        shuffle_enabled: false,
        shuffle_restore_queue: None,
    }
}
impl Room {
    pub(super) fn in_session(&self) -> bool {
        self.commands.is_some() || self.state.is_some()
    }

    pub(super) fn diagnostics(&self) -> String {
        self.state.as_ref().map_or_else(
            || {
                if self.commands.is_some() {
                    "连接中".into()
                } else {
                    "未连接".into()
                }
            },
            |s| {
                format!(
                    "{} · {} 人 · 队列 {} 首 · 版本 {} · 跟随{} · 成员控制{}",
                    if self.owner { "房主" } else { "成员" },
                    s.members.len(),
                    s.queue.len(),
                    s.version,
                    if self.follow { "开启" } else { "关闭" },
                    if s.settings.allow_member_control {
                        "开启"
                    } else {
                        "关闭"
                    }
                )
            },
        )
    }
    pub(super) fn connected(&self) -> bool {
        self.commands.is_some() || self.state.is_some()
    }
    pub fn view(&self, cx: &mut Context<Player>) -> Div {
        use super::Action::{Edit, Room as Do};
        let mut v = column().gap_3().child(self.message.clone());
        if self.commands.is_none() {
            for (i, label) in ["服务器", "昵称", "房间号或邀请链接"].iter().enumerate()
            {
                v = v.child(
                    row()
                        .child(button(*label, false, Edit(input::Kind::Room(i)), cx))
                        .child(if i == 2 && self.fields[i].contains("://") {
                            "已填写邀请链接".into()
                        } else {
                            self.fields[i].clone()
                        }),
                );
            }
            return v
                .child("创建时分享当前队列中的平台曲目信息（最多 500 首），不分享音频地址。")
                .child(
                    row()
                        .child(button("创建房间", true, Do(Op::Connect(true)), cx))
                        .child(button("加入房间", false, Do(Op::Connect(false)), cx)),
                );
        }
        v = v.child(button("退出房间", false, Do(Op::Leave), cx));
        if self.invite.is_some() {
            v = v.child(button("复制邀请链接", false, Do(Op::Invite), cx))
        }
        if let Some(s) = &self.state {
            v = v
                .child(format!(
                    "房间 {} · {} 人 · {}",
                    s.room_id,
                    s.members.len(),
                    s.members
                        .iter()
                        .take(12)
                        .map(|m| m.nickname.as_str())
                        .collect::<Vec<_>>()
                        .join("、")
                ))
                .child(
                    row()
                        .flex_wrap()
                        .child(settings::labeled(
                            "跟随房间队列与播放",
                            self.follow,
                            Do(Op::Follow),
                            cx,
                        ))
                        .when(self.owner || s.settings.allow_member_control, |r| {
                            r.child(button("播放", false, Do(Op::Control("PLAY")), cx))
                                .child(button("暂停", false, Do(Op::Control("PAUSE")), cx))
                                .child(button("同步本机进度", false, Do(Op::Control("SEEK")), cx))
                        }),
                )
                .child(column().id("shared-songs").overflow_y_scroll().children(
                    s.queue.iter().take(500).enumerate().map(|(i, t)| {
                        div().flex_none().py_2().truncate().child(format!(
                            "{} {} · {}",
                            if i as i32 == s.current_index {
                                "▶"
                            } else {
                                " "
                            },
                            t.name,
                            t.artist
                        ))
                    }),
                ));
        }
        v
    }
}
async fn request<T: serde::de::DeserializeOwned>(
    r: reqwest::RequestBuilder,
) -> Result<T, &'static str> {
    let mut response = r
        .send()
        .await
        .map_err(|_| "连接失败")?
        .error_for_status()
        .map_err(|_| "服务器拒绝请求")?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "接收失败")? {
        if data.len() + chunk.len() > 2 * 1024 * 1024 {
            return Err("房间数据过大");
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).map_err(|_| "房间数据格式错误")
}
type Update = Result<(LtRoomState, u64, bool, bool, Option<String>), &'static str>;
struct Sink(async_channel::Sender<LtSocketEnvelope>);
impl neri_common::events::EventSink for Sink {
    fn emit_json(&self, event: &str, data: Value) {
        match event {
            "lt:connected" => return,
            "lt:message" => {
                if let Ok(msg) = serde_json::from_value(data) {
                    if self.0.try_send(msg).is_ok() {
                        return;
                    }
                }
            }
            _ => {}
        }
        self.0.close();
    }
}
fn socket_url(root: &str, provided: Option<&str>, token: &str) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(&format!("{root}/ws")).ok()?;
    if let Some(mut candidate) = provided.and_then(|s| reqwest::Url::parse(s).ok()) {
        let scheme = match candidate.scheme() {
            "ws" => "http",
            "wss" => "https",
            _ => "",
        };
        if candidate.set_scheme(scheme).is_ok()
            && candidate.origin() == url.origin()
            && candidate.username().is_empty()
            && candidate.password().is_none()
        {
            return Some(candidate);
        }
    }
    url.query_pairs_mut().append_pair("token", token);
    Some(url)
}
async fn connect(
    client: &reqwest::Client,
    url: reqwest::Url,
) -> Option<(LtWsClient, async_channel::Receiver<LtSocketEnvelope>)> {
    let handshake = LtWsHandshake::default();
    let response = handshake
        .headers()
        .into_iter()
        .fold(client.get(url), |r, (k, v)| r.header(k, v))
        .send()
        .await
        .ok()?;
    if response.status() != 101
        || !handshake.accepts(response.headers().get("sec-websocket-accept")?.as_bytes())
    {
        return None;
    }
    let (tx, rx) = async_channel::bounded(32);
    let stream = response.upgrade().await.ok()?;
    Some((
        LtWsClient::from_upgraded(stream, std::sync::Arc::new(Sink(tx))).await,
        rx,
    ))
}
async fn worker(
    fields: [String; 3],
    initial: Option<LtInitialSnapshot>,
    rx: async_channel::Receiver<Value>,
    out: async_channel::Sender<Update>,
) -> Result<(), &'static str> {
    worker_as(fields, initial, rx, out, Uuid::new_v4().to_string()).await
}
async fn worker_as(
    fields: [String; 3],
    initial: Option<LtInitialSnapshot>,
    rx: async_channel::Receiver<Value>,
    out: async_channel::Sender<Update>,
    user: String,
) -> Result<(), &'static str> {
    let [mut base, nickname, mut id] = fields;
    let mut secret = None;
    if initial.is_none() && id.starts_with("neriplayer://listen-together/join?") {
        let link = reqwest::Url::parse(&id).map_err(|_| "无效邀请链接")?;
        let field = |key: &str| {
            link.query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.into_owned())
        };
        id = field("roomId").ok_or("缺少房间号")?;
        base = field("baseUrl").unwrap_or_else(|| Room::default().fields[0].clone());
        secret = field("secret");
    }
    let base = endpoint(&base).ok_or("请填写 HTTPS 服务器地址")?;
    if nickname.is_empty() || nickname.chars().count() > 32 {
        return Err("请输入 1–32 字昵称");
    }
    let client = crate::shell::http()
        .http1_only()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| "网络不可用")?;
    let create = initial.is_some();
    let req = if let Some(initial_snapshot) = initial {
        client
            .post(format!("{base}/api/rooms"))
            .json(&LtCreateRoomRequest {
                user_uuid: user.clone(),
                nickname: nickname.clone(),
                initial_snapshot,
            })
    } else {
        if !valid_id(&id) {
            return Err("房间号无效");
        }
        client
            .post(format!("{base}/api/rooms/{id}/join"))
            .json(&LtJoinRoomRequest {
                user_uuid: user.clone(),
                nickname: nickname.clone(),
                member_secret: None,
                join_secret: secret.clone(),
            })
    };
    let room: LtRoomResponse = request(req).await?;
    let rid = room.room_id.unwrap_or_else(|| id.clone());
    if !room.ok || !valid_id(&rid) || (!create && rid != id) {
        return Err("无法进入房间");
    }
    let token = room.token.filter(|s| !s.is_empty()).ok_or("缺少房间凭据")?;
    let root = format!("{base}/api/rooms/{rid}");
    let url = socket_url(&root, room.ws_url.as_deref(), &token).ok_or("房间地址错误")?;
    let mut session = LtSession::new();
    let invite = room.join_secret.as_ref().or(secret.as_ref()).map(|secret| {
        let mut link = reqwest::Url::parse("neriplayer://listen-together/join").unwrap();
        link.query_pairs_mut()
            .append_pair("roomId", &rid)
            .append_pair("secret", secret)
            .append_pair("baseUrl", &base);
        link.to_string()
    });
    let user = room.user_uuid.unwrap_or(user);
    session.update_room_if_current(
        session.generation(),
        LtSessionUpdate {
            base_url: base,
            room_id: Some(rid.clone()),
            user_uuid: user.clone(),
            nickname,
            token: Some(token.clone()),
            ws_url: room.ws_url,
            member_secret: room.member_secret,
            join_secret: room.join_secret,
        },
    );
    let mut socket = session.ws_client.lock().await;
    let mut incoming = async_channel::bounded(1).1;
    let mut retry = Instant::now();
    let mut refresh = retry + Duration::from_secs(2);
    let mut beat = retry;
    let mut last_seen = retry;
    let mut backoff = 1;
    let mut owner = room.role.as_deref().map_or(create, |v| v == "controller");
    let mut allowed = false;
    let mut version = i64::MIN;
    let mut failed = 0;
    while !rx.is_closed() && !out.is_closed() {
        let online = socket.is_some();
        let (s, expected, pushed) = tokio::select! {
            cmd=rx.recv()=>{
                let Ok(event)=cmd else{break};
                if !owner && (!allowed || !event["type"].as_str().is_some_and(|t|t.starts_with("REQUEST_"))){
                    let _=out.send(Err("无房间控制权限")).await;continue
                }
                if let Some(ws)=socket.as_ref() && ws.send(&event.to_string()).is_ok(){continue}
                let reply = request::<LtControlResponse>(
                    client
                        .post(format!("{root}/control"))
                        .bearer_auth(&token)
                        .json(&event),
                )
                .await;
                if !reply.is_ok_and(|r| r.ok) {
                    let _ = out.send(Err("房间控制未被接受")).await;
                }
                refresh=Instant::now();continue
            },
            _=sleep_until(retry),if !online=>{
                if let Ok(Some((ws,events)))=tokio::time::timeout(Duration::from_secs(3),connect(&client,url.clone())).await{
                    *socket=Some(ws);
                    incoming=events;
                    last_seen=Instant::now();
                    beat=last_seen;
                    refresh=last_seen+Duration::from_secs(2);
                }else{
                    refresh=Instant::now();
                    retry=Instant::now()+Duration::from_secs(backoff);
                    backoff=(backoff*2).min(30);
                }
                continue
            },
            _=sleep_until(beat),if online=>{
                let ws=socket.as_ref().unwrap();
                let sent=if owner{ws.send(&json!({"type":"HEARTBEAT","eventId":Uuid::new_v4().to_string()}).to_string())}else{ws.send_ping(None,false)};
                if sent.is_err() || last_seen.elapsed()>Duration::from_secs(45){incoming.close();}
                beat=Instant::now()+Duration::from_secs(if owner{22}else{20});
                continue
            },
            msg=incoming.recv(),if online=>{
                let Ok(m)=msg else{
                    socket.take().unwrap().disconnect().await;
                    refresh=Instant::now();
                    retry=refresh+Duration::from_secs(backoff);
                    backoff=(backoff*2).min(30);
                    continue
                };
                if m.room_id.as_ref().is_some_and(|id|id!=&rid){continue}
                if m.r#type=="room_closed"{return Err("房间已关闭")}
                last_seen=Instant::now();
                if m.ok==Some(false)||m.result.as_ref().is_some_and(|r|!r.ok)||m.r#type=="error"{
                    let _=out.send(Err("房间控制未被接受")).await;
                    refresh=last_seen;continue
                }
                let applied=m.result.and_then(|r|r.applied);
                let pos=m.expected_position_ms.or_else(||applied.as_ref()?.expected_position_ms);
                let Some(state)=m.state.or_else(||applied?.state) else{
                    if m.version.is_some_and(|v|v>version){refresh=last_seen}
                    continue
                };
                (state,pos,true)
            },
            _=sleep_until(refresh)=>{
                let state=request::<LtStateResponse>(client.get(format!("{root}/state")).bearer_auth(&token)).await;
                refresh=Instant::now()+Duration::from_millis(1500);
                match state{
                    Ok(LtStateResponse{ok:true,state:Some(s),expected_position_ms,..}) if s.room_id==rid=>(s,expected_position_ms,false),
                    _=>{
                        failed+=1;
                        if failed>=3 && !online{break}
                        let _=out.send(Err("房间连接中断，正在重试")).await;continue
                    }
                }
            }
        };
        if s.room_id != rid || s.version < version {
            continue;
        }
        if s.room_status == "closed" {
            return Err("房间已关闭");
        }
        if online {
            refresh = Instant::now() + Duration::from_secs(30);
            backoff = 1;
        }
        failed = 0;
        version = s.version;
        owner = s
            .controller_user_uuid
            .as_deref()
            .map_or(owner, |v| v == user);
        allowed = s.settings.allow_member_control;
        let pos = expected.unwrap_or(s.playback.base_position_ms).max(0) as u64;
        if out
            .send(Ok((s, pos, owner, pushed, invite.clone())))
            .await
            .is_err()
        {
            break;
        }
    }
    if let Some(ws) = socket.take() {
        ws.disconnect().await
    }
    drop(socket);
    let credentials = session.begin_leave().ok_or("房间会话已失效")?;
    let left = request::<LtControlResponse>(
        client
            .post(format!("{root}/leave"))
            .bearer_auth(credentials.token)
            .json(&json!({})),
    )
    .await;
    if !left.is_ok_and(|r| r.ok) {
        Err("服务器未确认退出")
    } else if failed >= 3 {
        Err("连接已断开")
    } else {
        Ok(())
    }
}
impl Player {
    pub(super) fn room_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let shell = self.shell.as_mut().unwrap();
        if matches!(op, Op::Connect(_)) {
            shell.save()
        }
        let prefs = &shell.state.prefs;
        let r = &mut shell.room;
        match op {
            Op::Invite => {
                if let Some(link) = r.invite.clone() {
                    cx.write_to_clipboard(ClipboardItem::new_string(link));
                    r.message = "已复制邀请链接".into()
                }
            }
            Op::Follow => {
                r.follow = !r.follow;
                self.follow_room(cx);
            }
            Op::Leave => {
                r.invite = None;
                r.epoch += 1;
                r.commands = None;
                r.state = None;
                r.follow = false;
                r.message = "已退出".into();
                self.follow_room(cx);
            }
            Op::Control(kind) => {
                let mut event = json!({"type":if r.owner{kind.into()}else{format!("REQUEST_{kind}")},"eventId":Uuid::new_v4().to_string()});
                if kind == "SEEK" {
                    let Some(a) = &self.audio else { return };
                    if !same_track(a, r.state.as_ref()) {
                        r.message = "请先播放房间当前曲目".into();
                        return;
                    }
                    event["positionMs"] = json!(a.engine.position_ms());
                }
                if let Some(tx) = &r.commands {
                    if tx.try_send(event).is_err() {
                        r.message = "操作过快".into()
                    }
                }
            }
            Op::Connect(create) if r.commands.is_none() => {
                if create
                    && self
                        .audio
                        .as_ref()
                        .and_then(|a| a.queue.current())
                        .and_then(share)
                        .is_none()
                {
                    r.message = "请先播放可共享的平台曲目".into();
                    return;
                }
                let (tx, rx) = async_channel::bounded(8);
                let (out, updates) = async_channel::bounded(2);
                r.epoch += 1;
                let epoch = r.epoch;
                let fields = std::array::from_fn(|i| r.fields[i].clone());
                if fields[2].contains("://") {
                    r.fields[2].clear()
                }
                let user = prefs.room_id.clone();
                let initial = create.then(|| {
                    let mut initial = snapshot(self.audio.as_ref());
                    initial.settings.allow_member_control = prefs.member_control;
                    initial.settings.auto_pause_on_member_change = prefs.pause_changes;
                    initial.settings.share_audio_links = prefs.share_links;
                    initial
                });
                r.commands = Some(tx);
                r.message = "正在连接…".into();
                std::thread::spawn(move || {
                    let result = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .map_err(|_| "网络初始化失败")
                        .and_then(|rt| {
                            rt.block_on(worker_as(fields, initial, rx, out.clone(), user))
                        });
                    if let Err(e) = result {
                        let _ = out.send_blocking(Err(e));
                    }
                });
                cx.spawn(async move |this, cx| {
                    while let Ok(update) = updates.recv().await {
                        if !this
                            .update(cx, |p, cx| {
                                let r = &mut p.shell.as_mut().unwrap().room;
                                if epoch != r.epoch {
                                    return false;
                                }
                                match update {
                                    Err(e) => r.message = e.into(),
                                    Ok((s, pos, owner, pushed, invite)) => {
                                        r.invite = invite;
                                        r.owner = owner;
                                        let playing =
                                            s.playback.state.eq_ignore_ascii_case("playing");
                                        r.message = format!(
                                            "{} · {} · {}:{:02}",
                                            if pushed { "实时" } else { "HTTP" },
                                            if playing { "播放中" } else { "已暂停" },
                                            pos / 60000,
                                            pos / 1000 % 60
                                        );
                                        r.state = Some(s);
                                        r.anchor = (pos, Instant::now());
                                        if r.follow {
                                            p.follow_room(cx)
                                        }
                                    }
                                }
                                cx.notify();
                                true
                            })
                            .unwrap_or(false)
                        {
                            break;
                        }
                    }
                    let _ = this.update(cx, |p, cx| {
                        let r = &mut p.shell.as_mut().unwrap().room;
                        if epoch == r.epoch {
                            r.commands = None;
                            r.invite = None;
                            r.state = None;
                            r.follow = false;
                            p.follow_room(cx);
                            cx.notify()
                        }
                    });
                })
                .detach();
            }
            _ => {}
        }
    }
}
fn local_track(t: &LtTrack) -> Option<TrackInfo> {
    use neri_model::TrackSource;
    let id = &t.audio_id;
    if !valid_id(id) {
        return None;
    }
    let (source, prefix, album) = match t.channel_id.as_str() {
        "netease" if id.parse::<u64>().ok()? > 0 => {
            (TrackSource::Netease, "netease", t.album.clone())
        }
        "youtubeMusic" => (TrackSource::Youtube, "youtube", t.album.clone()),
        "bilibili" => {
            let album = match &t.sub_audio_id {
                Some(cid) => Some(format!("Bilibili|{}", cid.parse::<u64>().ok()?)),
                None => None,
            };
            (TrackSource::Bilibili, "bilibili", album)
        }
        _ => return None,
    };
    let track = TrackInfo {
        id: id.clone(),
        title: t.name.clone(),
        artist: t.artist.clone(),
        album: album.unwrap_or_default(),
        duration_ms: t.duration_ms,
        source,
        url: format!("{prefix}:{id}"),
        cover_url: None,
        added_at: 0,
        sync_payload: None,
        playlist_key: None,
    };
    (share(&track)?.stable_key == t.stable_key).then_some(track)
}
fn shared_queue(s: &LtRoomState) -> Option<PlayQueue> {
    let mut q = PlayQueue::new();
    let i = usize::try_from(s.current_index).ok()?;
    let target = s.track.as_ref().or_else(|| s.queue.get(i))?;
    let current = local_track(target)?;
    if s.queue
        .get(i)
        .is_some_and(|t| t.stable_key == target.stable_key)
        && i < 500
    {
        let mut tracks: Vec<_> = s.queue[..i].iter().filter_map(local_track).collect();
        let idx = tracks.len();
        tracks.push(current);
        tracks.extend(s.queue.iter().take(500).skip(i + 1).filter_map(local_track));
        q.set_tracks(tracks, idx);
    } else {
        q.set_tracks(vec![current], 0)
    }
    Some(q)
}
impl Player {
    fn follow_room(&mut self, cx: &mut Context<Self>) {
        let shell = self.shell.as_mut().unwrap();
        let r = &mut shell.room;
        let pending = r
            .pending
            .take()
            .filter(|(gen_id, _, _)| *gen_id == shell.generation && shell.resolving);
        let state = r.state.as_ref().filter(|_| r.follow);
        let Some((s, q)) = state.and_then(|s| Some((s, shared_queue(s)?))) else {
            if r.follow {
                r.message.push_str(" · 无可跟随的曲目")
            }
            if pending.is_some() {
                shell.cancel_open()
            }
            return;
        };
        let playing = s.playback.state.eq_ignore_ascii_case("playing");
        let track = q.current().unwrap();
        let pos = r.anchor.0.saturating_add(if playing {
            r.anchor.1.elapsed().as_millis() as u64
        } else {
            0
        });
        let pos = if track.duration_ms > 0 {
            pos.min(track.duration_ms - 1)
        } else {
            pos
        };
        let key = share(track).unwrap().stable_key;
        if let Some(a) = self.audio.as_mut()
            && same_track(a, Some(s))
        {
            a.queue = q.into();
            if a.engine.position_ms().abs_diff(pos) > 800 {
                a.seek(pos)
            }
            if playing != a.engine.is_playing {
                a.toggle()
            }
            if pending.is_some() {
                shell.cancel_open()
            }
            self.refresh();
        } else if pending
            .as_ref()
            .is_some_and(|(_, k, p)| *k == key && *p == playing)
        {
            r.pending = pending;
        } else {
            self.open_at(q, !playing, pos, cx);
            let shell = self.shell.as_mut().unwrap();
            shell.room.pending = Some((shell.generation, key, playing));
        }
    }
}
fn same_track(a: &Audio, state: Option<&LtRoomState>) -> bool {
    let Some(s) = state else { return false };
    let target = s
        .track
        .as_ref()
        .or_else(|| s.queue.get(s.current_index as usize));
    a.queue
        .current()
        .and_then(share)
        .zip(target)
        .is_some_and(|(local, t)| {
            local.stable_key == t.stable_key
                && local.channel_id == t.channel_id
                && local.audio_id == t.audio_id
        })
}
fn fixture_snapshot() -> LtInitialSnapshot {
    let mut initial = snapshot(None);
    let t:LtTrack=serde_json::from_value(json!({"channelId":"netease","audioId":"42","stableKey":"netease:42","name":"GPUI Test","artist":"Fixture","durationMs":60000})).unwrap();
    initial.track = Some(t.clone());
    initial.queue.push(t);
    initial
}
impl Player {
    pub(super) fn check_follow(&mut self, cx: &mut Context<Self>) {
        let mut t = fixture_snapshot().track.unwrap();
        t.audio_id = "43".into();
        t.stable_key = "netease:43".into();
        let room = &mut self.shell.as_mut().unwrap().room;
        room.state=Some(serde_json::from_value(json!({"roomId":"TEST","version":1,"queue":[fixture_snapshot().track,t],"currentIndex":1,"playback":{"state":"playing"}})).unwrap());
        room.anchor = (0, Instant::now());
        self.room_action(Op::Follow, cx);
    }
}
pub(crate) fn check_online() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let base = Room::default().fields[0].clone();
            let (host, rx) = async_channel::bounded(2);
            let (out, updates) = async_channel::bounded(16);
            let h = tokio::spawn(worker(
                [base.clone(), "GPUI Test".into(), String::new()],
                Some(fixture_snapshot()),
                rx,
                out,
            ));
            let mut guest = None;
            let result = tokio::time::timeout(Duration::from_secs(20), async {
                let (s, _, owner, live, invite) =
                    updates.recv().await.map_err(|_| "创建或连接失败")??;
                println!("create: controller={owner}, websocket={live}");
                if !owner {
                    return Err("未获得房主权限");
                }
                let (tx, rx) = async_channel::bounded(2);
                let (out, events) = async_channel::bounded(16);
                guest = Some((
                    tx,
                    tokio::spawn(worker(
                        [base, "GPUI Listener".into(), invite.unwrap_or(s.room_id)],
                        None,
                        rx,
                        out,
                    )),
                ));
                let (state, _, _, live, _) = events.recv().await.map_err(|_| "加入失败")??;
                println!("join: members={}, websocket={live}", state.members.len());
                if state.members.len() < 2 {
                    return Err("成员列表不完整");
                }
                loop {
                    let (s, _, _, push, _) = updates.recv().await.map_err(|_| "连接中断")??;
                    if push && s.members.len() >= 2 {
                        break;
                    }
                }
                host.send(
                    json!({"type":"SEEK","positionMs":2400,"eventId":Uuid::new_v4().to_string()}),
                )
                .await
                .map_err(|_| "控制失败")?;
                loop {
                    let (s, pos, _, push, _) = events.recv().await.map_err(|_| "听众断开")??;
                    if push && s.version > state.version && pos == 2400 {
                        println!(
                            "WebSocket SEEK: version {} -> {}, position={pos}ms",
                            state.version, s.version
                        );
                        break;
                    }
                }
                Ok::<_, &str>(())
            })
            .await;
            if let Some((tx, g)) = guest {
                drop(tx);
                println!("listener exit: {:?}", g.await.unwrap())
            }
            drop(host);
            drop(updates);
            println!("controller exit: {:?}", h.await.unwrap());
            result.expect("online room timeout").expect("online room");
            println!("PASS online room membership and WebSocket seek");
        })
}
pub(super) fn verify() {
    assert!(endpoint("https://name:secret@example.com").is_none());
    assert!(!valid_id("../a"));
    let base = format!(
        "http://127.0.0.1:{}",
        std::env::var("NERI_TEST_PORT").unwrap()
    );
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            for create in [true, false] {
                let (tx, rx) = async_channel::bounded(2);
                let (out, updates) = async_channel::bounded(2);
                let handle = tokio::spawn(worker(
                    [base.clone(), "fixture".into(), "ABC123".into()],
                    create.then(fixture_snapshot),
                    rx,
                    out,
                ));
                let (_, pos, owner,_,_) = updates.recv().await.unwrap().unwrap();
                assert_eq!((pos, owner), (850, create));
                tx.send(json!({"type":if owner{"PAUSE"}else{"REQUEST_PAUSE"}})).await.unwrap();
                let (_, pos, _,_,_) = updates.recv().await.unwrap().unwrap();
                assert_eq!(pos, 1700);
                drop(tx);
                handle.await.unwrap().unwrap();
            }
            let (tx,rx)=async_channel::bounded(2);
            let (out,updates)=async_channel::bounded(4);
            let h=tokio::spawn(worker([base,"realtime".into(),String::new()],Some(fixture_snapshot()),rx,out));
            let (s,_,_,live,_)=updates.recv().await.unwrap().unwrap();
            assert!(live);
            let q=shared_queue(&s).unwrap();
            assert_eq!(q.current().unwrap().url,"netease:42");
            tx.send(json!({"type":"PAUSE"})).await.unwrap();
            loop{
                let (s,pos,_,live,_)=updates.recv().await.unwrap().unwrap();
                assert!(s.version>=5);
                if !live{continue}
                assert_eq!((s.version,pos),(6,2400));
                let q=shared_queue(&s).unwrap();
                assert_eq!(q.tracks.len(),3);
                assert_eq!(q.current_index,Some(1));
                assert_eq!(q.current().unwrap().url,"bilibili:BV42");
                assert_eq!(share(q.current().unwrap()).unwrap().stable_key,"bilibili:BV42:123");
                break
            }
            drop(tx);
            h.await.unwrap().unwrap();
            println!("PASS WebSocket push, heartbeat, control, reconnect and cross-track queue with duplicates");
        });
    println!(
        "PASS room create, join, authenticated state, stale version rejection, pause and leave"
    );
}
