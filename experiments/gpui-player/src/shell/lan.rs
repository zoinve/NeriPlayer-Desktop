//! Protocol-v9 LAN rooms. Only the host knows the selected local path.
use super::Action::Lan;
use super::*;
use neri_lanltw::{
    client::{LanQueueControlAdmission, LanQueueControlDecision},
    net::media_server::LanMediaServer,
    queue_transfer::{LanQueueAssembler, MAX_ENTRIES},
};
use neri_lanltw::{
    codec,
    model::*,
    net::{
        clock::now_ms,
        discovery::{DiscoveredRoom, LanDiscovery},
        media_server::MediaBody,
        ws_client::{ClientEvent, LanWsClient},
    },
    ntp::LanNtpEstimator,
};
use sha2::{Digest, Sha256};
use std::{collections::VecDeque, sync::Arc};
use std::{net::SocketAddr, time::Instant};
use tokio::sync::mpsc;
use uuid::Uuid;
mod queue;
use queue::*;

#[allow(dead_code)]
#[rustfmt::skip]
#[path="../../../../src-tauri/src/lan/host.rs"]
mod host;
#[rustfmt::skip]
#[path="../../../../src-tauri/src/lan/queue_sender.rs"]
mod queue_sender;
mod source {
    pub(crate) struct Publication {
        pub resource: neri_lanltw::model::LanStreamResource,
        pub extras: Vec<String>,
    }
}

#[derive(Clone, Copy)]
pub(super) enum Op {
    Tab(bool),
    Create,
    Join(Option<usize>),
    Leave,
    Toggle,
    Seek(i64),
    Permissions(bool),
    Step(bool),
    Select(usize),
    Move(usize, bool),
    Remove(usize),
    Add(usize),
    Mode(bool),
    Page(usize),
}
#[derive(Clone)]
struct Local {
    library: Vec<(LanTrack, TrackInfo)>,
    index: usize,
    repeat: i32,
    shuffle: bool,
    position: f64,
    playing: bool,
}
enum Target {
    Host(Local),
    Peer(SocketAddr, Option<String>),
}
enum Event {
    Listening(String),
    Room(LanRoom),
    Queue(LanQueueState),
    Retry,
    Clock(f64, bool),
    Hold(i64),
    Load(i64, LanFileResource, LanTrack, f64, bool),
    Download(i64, tempfile::NamedTempFile),
    Arm(i64, String),
    Plan(i64, f64, LanAction),
    Error(String),
}
enum Command {
    DisconnectTest,
    Send(Box<LanMessage>),
    Download(i64, LanFileResource),
}
struct Link {
    tx: mpsc::Sender<Command>,
    rx: mpsc::Receiver<Event>,
    seek: mpsc::Sender<u64>,
    host: bool,
    room: LanRoom,
    addr: String,
    rtt: f64,
    synced: bool,
    revision: i64,
    media: String,
    plan: Option<(f64, LanAction)>,
    sample: Option<(i64, f64, f64)>,
    pending: Option<(LanFileResource, LanTrack, f64, bool)>,
    file: Option<tempfile::NamedTempFile>,
    previous: Option<Audio>,
    catalog: Vec<(LanTrack, TrackInfo)>,
    retries: usize,
    page: usize,
}
impl Link {
    fn send(&self, m: LanMessage) {
        let _ = self.tx.try_send(Command::Send(Box::new(m)));
    }
    fn reply(&self, kind: &str) {
        self.send(LanMessage {
            revision: Some(self.revision),
            load_generation: Some(self.revision),
            media_id: Some(self.media.clone()),
            audio_source: self
                .room
                .playback
                .track
                .as_ref()
                .map(|t| t.stable_key.clone()),
            ..LanMessage::new(kind)
        })
    }
    fn control(&self, kind: &str, seconds: f64) {
        let Some(track) = self.room.playback.track.clone() else {
            return;
        };
        self.send(LanMessage {
            track_time_seconds: Some(seconds.max(0.)),
            audio_source: Some(track.stable_key.clone()),
            track: Some(track),
            intent: Some(kind.into()),
            ..LanMessage::new(if kind == "PAUSE" { "PAUSE" } else { "PLAY" })
        })
    }
}
#[derive(Default)]
pub(super) struct Session {
    pub tab: bool,
    scan: Option<(LanDiscovery, std::sync::mpsc::Receiver<Vec<DiscoveredRoom>>)>,
    nearby: Vec<DiscoveredRoom>,
    link: Option<Link>,
    note: String,
}
impl Session {
    pub fn active(&self) -> bool {
        self.link.is_some()
    }
    pub fn guest(&self) -> bool {
        self.link.as_ref().is_some_and(|l| !l.host)
    }
    pub fn finished(&self) {
        if let Some(l) = &self.link
            && l.host
        {
            l.reply("LAN_TRACK_FINISHED")
        }
    }
    fn browse(&mut self, on: bool) {
        if !on {
            if let Some((d, _)) = self.scan.take() {
                d.stop_browse()
            }
            self.nearby.clear();
        } else if self.scan.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            match LanDiscovery::new().and_then(|d| {
                d.browse(LAN_PROTOCOL_VERSION as u32, move |list| {
                    let _ = tx.send(list);
                })?;
                Ok(d)
            }) {
                Ok(d) => self.scan = Some((d, rx)),
                Err(_) => self.note = "附近房间扫描不可用，请输入地址".into(),
            }
        }
    }
    fn launch(&mut self, name: String, target: Target) {
        self.browse(false);
        self.note.clear();
        let host = matches!(target, Target::Host(_));
        let (tx, mut commands) = mpsc::channel(64);
        let (events, rx) = mpsc::channel(64);
        let (seek, mut seeks) = mpsc::channel(32);
        self.link = Some(Link {
            catalog: match &target {
                Target::Host(local) => local.library.clone(),
                _ => vec![],
            },
            retries: 0,
            page: 0,
            tx,
            rx,
            seek,
            host,
            room: Default::default(),
            addr: String::new(),
            rtt: 0.,
            synced: false,
            revision: -1,
            media: String::new(),
            plan: None,
            sample: None,
            pending: None,
            file: None,
            previous: None,
        });
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            let result = rt.block_on(async {
                let mut target = target;
                let mut pinned = None;
                for retry in 0..=5 {
                    let remote = match &target {
                        Target::Peer(addr, _) => Some(*addr),
                        _ => None,
                    };
                    let result = run(
                        name.clone(),
                        target,
                        &mut commands,
                        &mut seeks,
                        &events,
                        &mut pinned,
                    )
                    .await;
                    let (Some(addr), Some(key), Err("房间连接断开" | "房间无响应")) =
                        (remote, pinned.clone(), result)
                    else {
                        return result;
                    };
                    if retry == 5 {
                        return result;
                    }
                    let _ = events.send(Event::Retry).await;
                    tokio::select! {
                        _=events.closed()=>return Ok(()),
                        _=tokio::time::sleep(Duration::from_millis(800<<retry.min(3)))=>{}
                    }
                    while commands.try_recv().is_ok() {}
                    while seeks.try_recv().is_ok() {}
                    target = Target::Peer(addr, Some(key));
                }
                unreachable!()
            });
            if let Err(msg) = result {
                let _ = events.try_send(Event::Error(msg.into()));
            }
        });
    }
}

async fn publish(media: &LanMediaServer, path: PathBuf) -> Result<LanStreamResource, &'static str> {
    use tokio::io::AsyncReadExt;
    let mut file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| "无法读取音源")?;
    let mut buf = vec![0; 256 * 1024];
    let mut hash = Sha256::new();
    let mut len = 0u64;
    loop {
        let n = file.read(&mut buf).await.map_err(|_| "音源读取失败")?;
        if n == 0 {
            break;
        }
        len += n as u64;
        if len > 1024 * 1024 * 1024 {
            return Err("本地音源超过 1 GB");
        }
        hash.update(&buf[..n]);
    }
    let mime = match path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" | "aac" => "audio/mp4",
        _ => "application/octet-stream",
    };
    let id = Uuid::new_v4().to_string();
    media.publish(&id, mime, MediaBody::File { path, len });
    Ok(LanStreamResource {
        media_id: id,
        mime_type: mime.into(),
        byte_length: Some(len as i64),
        sha256: Some(format!("{:x}", hash.finalize())),
        ..Default::default()
    })
}
async fn receive(
    addr: SocketAddr,
    token: &str,
    f: LanFileResource,
) -> Option<tempfile::NamedTempFile> {
    use tokio::io::AsyncWriteExt;
    if !(1..=1_073_741_824).contains(&f.byte_length) {
        return None;
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(90))
        .build()
        .ok()?;
    let mut response = client
        .get(format!("http://{addr}/media/{}", f.media_id))
        .bearer_auth(token)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let tmp = tempfile::NamedTempFile::new().ok()?;
    let mut out = tokio::fs::File::from_std(tmp.reopen().ok()?);
    let mut hash = Sha256::new();
    let mut count = 0;
    while let Some(chunk) = response.chunk().await.ok()? {
        count += chunk.len() as i64;
        if count > f.byte_length {
            return None;
        }
        hash.update(&chunk);
        out.write_all(&chunk).await.ok()?;
    }
    out.flush().await.ok()?;
    (count == f.byte_length && format!("{:x}", hash.finalize()) == f.sha256).then_some(tmp)
}
async fn run(
    name: String,
    target: Target,
    commands: &mut mpsc::Receiver<Command>,
    seeks: &mut mpsc::Receiver<u64>,
    events: &mpsc::Sender<Event>,
    pinned: &mut Option<String>,
) -> Result<(), &'static str> {
    let mut hello = LanMessage {
        protocol_version: LAN_PROTOCOL_VERSION,
        name: Some(name.clone()),
        ..LanMessage::new("HELLO")
    };
    let mut initial = None;
    let mut hosting = None;
    let mut media = None;
    let (keep, mut kept) = mpsc::channel(4);
    let addr = match target {
        Target::Peer(addr, key) => {
            hello.room_id = key;
            addr
        }
        Target::Host(local) => {
            let (mut h, mut inbox) = host::HostRoom::start(&name, LanPermissions::default())
                .await
                .map_err(|_| "创建房间失败")?;
            let port = h.port();
            media = Some(h.media.clone());
            hello.host_token = Some(h.token.clone());
            hello.room_id = Some(h.room_id.clone());
            initial = Some(local);
            let address = neri_lanltw::net::host_address().unwrap_or_else(|| "127.0.0.1".into());
            let _ = events
                .send(Event::Listening(format!("{address}:{port}")))
                .await;
            let discovery = LanDiscovery::new().ok().filter(|d| {
                d.advertise(&h.room_id, &name, port, LAN_PROTOCOL_VERSION as u32)
                    .is_ok()
            });
            if discovery.is_none() {
                let _ = events
                    .send(Event::Error("广播不可用，请使用地址加入".into()))
                    .await;
            }
            let (stop, mut done) = tokio::sync::oneshot::channel::<()>();
            let task = tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_millis(100));
                loop {
                    tokio::select! {
                        _=&mut done=>break,
                        _=tick.tick()=>h.tick(),
                        Some(publication)=kept.recv()=>h.keep(publication),
                        event=inbox.recv()=>match event{Some(e)=>{h.on_event(e);},None=>break}
                    }
                }
                if let Some(d) = discovery {
                    d.unregister()
                }
                h.stop().await;
            });
            hosting = Some((stop, task));
            SocketAddr::from(([127, 0, 0, 1], port))
        }
    };
    let (tx, mut incoming) = mpsc::unbounded_channel();
    let client = Arc::new(LanWsClient::connect(
        format!("ws://{addr}/ws"),
        codec::encode(&hello).unwrap(),
        tx,
    ));
    let socket = client.clone();
    let (failed, mut failures) = mpsc::unbounded_channel();
    let sender = queue_sender::QueueSender::spawn(
        move |m| codec::encode(&m).is_ok_and(|s| socket.send(s)),
        move |code| {
            let _ = failed.send(code);
        },
    );
    let mut assembler = LanQueueAssembler::default();
    let mut queue = None::<LanQueueState>;
    let mut waiting = VecDeque::new();
    let mut replay = VecDeque::new();
    let mut ack = None;
    let mut started = false;
    let initial_id = Uuid::new_v4().to_string();
    let mut publishing = None::<tokio::task::JoinHandle<()>>;
    let send = |m: LanMessage| codec::encode(&m).is_ok_and(|s| client.send(s));
    let mut clock = LanNtpEstimator::default();
    let mut tick = tokio::time::interval(Duration::from_millis(65));
    let mut welcomed = false;
    let mut synced = false;
    let mut offset = 0.;
    let mut rtt = 0.;
    let mut probe = 0;
    let mut sent = [0.; 2];
    let mut next_probe = 0.;
    let mut endpoint = None::<(SocketAddr, String)>;
    let mut track = None::<LanTrack>;
    let mut transfer = None::<tokio::task::JoinHandle<()>>;
    let mut last = Instant::now();
    let trace = std::env::var_os("NERI_LAN_ROLE").is_some();
    let result = loop {
        if !started
            && synced
            && let (Some(local), Some(q), Some(rev)) = (&initial, &queue, ack)
            && q.revision >= rev
        {
            started = true;
            let t = &local.library[local.index].0;
            if q.entries
                .iter()
                .any(|e| Some(&e.id) == q.current_id.as_ref() && e.track.stable_key == t.stable_key)
            {
                send(LanMessage {
                    track: Some(t.clone()),
                    audio_source: Some(t.stable_key.clone()),
                    track_time_seconds: Some(local.position),
                    intent: Some(
                        if local.playing {
                            "START"
                        } else {
                            "START_PAUSED"
                        }
                        .into(),
                    ),
                    queue_revision: Some(q.revision),
                    queue_current_id: q.current_id.clone(),
                    ..LanMessage::new("PLAY")
                });
            }
        }
        let (mut m, received) = if let Some(pair) = replay.pop_front() {
            pair
        } else {
            tokio::select! {
                Some(code)=failures.recv()=>break Err(if code=="QUEUE_LIMIT"{"共享队列过大"}else{"房间连接断开"}),
                _=events.closed()=>break Ok(()),
                _=tick.tick()=>{
                    if last.elapsed()>Duration::from_secs(12){break Err("房间无响应")}
                    if welcomed && now_ms()>=next_probe{
                        let t=now_ms();
                        sent[(probe%2) as usize]=t;
                        send(LanMessage{t0:Some(t),probe_group_id:Some(probe/2),probe_group_index:Some(probe%2),client_rtt:Some(rtt),..LanMessage::new("NTP_REQUEST")});
                        probe+=1;
                        next_probe=t+if synced && probe%2==0{1800.}else{40.};
                    }
                    continue
                }
                cmd=commands.recv()=>{match cmd{
                    None=>break Ok(()),
                    Some(Command::DisconnectTest)=>break Err("房间连接断开"),
                    Some(Command::Send(m)) if m.queue_edit.is_some()=>{if !sender.offer(*m){break Err("房间连接断开")}}
                    Some(Command::Send(m))=>{send(*m);}
                    Some(Command::Download(rev,file))=>{
                        if let Some(task)=transfer.take(){task.abort()}
                        let Some((remote,token))=endpoint.clone() else{break Err("缺少音源授权")};
                        let tx=events.clone();
                        transfer=Some(tokio::spawn(async move{
                            let e=match receive(remote,&token,file).await{Some(tmp)=>Event::Download(rev,tmp),None=>Event::Error("音源传输或校验失败".into())};
                            let _=tx.send(e).await;
                        }));
                    }
                }continue}
                Some(mut ms)=seeks.recv()=>{
                    while let Ok(new)=seeks.try_recv(){ms=new}
                    if let Some(t)=&track{send(LanMessage{track:Some(t.clone()),audio_source:Some(t.stable_key.clone()),intent:Some("SEEK".into()),track_time_seconds:Some(ms as f64/1000.),..LanMessage::new("PLAY")});}
                    continue
                }
                event=incoming.recv()=>match event{
                    Some(ClientEvent::Text{text,received_at})=>match codec::decode(&text){Some(m)=>(m,received_at),None=>continue},
                    Some(ClientEvent::RoomClosed)=>break Err("房主已结束房间"),
                    _=>break Err("房间连接断开")
                }
            }
        };
        last = Instant::now();
        if welcomed {
            match m.r#type.as_str() {
                "LAN_QUEUE_CHUNK" => {
                    let Some(chunk) = m.queue_chunk.filter(|c| c.kind == "STATE") else {
                        break Err("队列分片无效");
                    };
                    if trace && chunk.index == 0 {
                        println!("LAN receiving chunked snapshot {} bytes", chunk.byte_length)
                    }
                    let receipt = assembler.accept("server", &chunk, received);
                    if receipt.error.is_some() {
                        break Err("共享队列传输失败");
                    }
                    if let Some(a) = receipt.ack {
                        send(LanMessage {
                            queue_ack: Some(a),
                            ..LanMessage::new("LAN_QUEUE_ACK")
                        });
                    }
                    let Some(state) = receipt.message else {
                        continue;
                    };
                    m = state;
                }
                "LAN_QUEUE_ACK" => {
                    if let Some(a) = m.queue_ack {
                        sender.acknowledge(a)
                    }
                    continue;
                }
                "LAN_QUEUE_EDIT_RESULT" => {
                    if let Some(r) = m.queue_edit_result
                        && r.request_id == initial_id
                    {
                        if r.code.is_some() {
                            break Err("房间初始队列被拒绝");
                        }
                        ack = Some(r.revision);
                    }
                    continue;
                }
                _ => {}
            }
            match LanQueueControlAdmission::decide(&m, queue.as_ref()) {
                LanQueueControlDecision::Stale => continue,
                LanQueueControlDecision::Wait => {
                    if waiting.len() >= 64 {
                        break Err("队列同步超时");
                    }
                    waiting.push_back((m, received));
                    continue;
                }
                _ => {}
            }
        }
        if trace
            && !matches!(
                m.r#type.as_str(),
                "NTP_RESPONSE" | "LIVENESS_PING" | "ROOM_EVENT"
            )
        {
            println!("LAN rx {} {:?}", m.r#type, m.revision);
        }
        let event = match m.r#type.as_str() {
            "WELCOME" => {
                if welcomed || m.protocol_version != LAN_PROTOCOL_VERSION {
                    break Err("房间版本不匹配");
                }
                let Some(room) = m.room else {
                    break Err("房间信息不完整");
                };
                if hello.room_id.as_ref().is_some_and(|id| id != &room.id) {
                    break Err("房间已变更");
                }
                welcomed = true;
                *pinned = Some(room.id.clone());
                if let Some(local) = &initial {
                    let edit = LanQueueEdit {
                        tracks: local.library.iter().map(|(t, _)| t.clone()).collect(),
                        current_index: Some(local.index as i32),
                        repeat_mode: Some(local.repeat),
                        shuffle_enabled: Some(local.shuffle),
                        request_id: Some(initial_id.clone()),
                        ..LanQueueEdit::new("INITIAL")
                    };
                    if !sender.offer(edit_message(edit)) {
                        break Err("共享队列发送失败");
                    }
                }
                endpoint = m
                    .media_port
                    .and_then(|p| u16::try_from(p).ok())
                    .zip(m.media_token)
                    .map(|(p, t)| (SocketAddr::new(addr.ip(), p), t));
                track = room.playback.track.clone();
                Event::Room(room)
            }
            "LAN_ERROR" if m.code.as_deref() == Some("DENIED") => {
                Event::Error("房主未授权此操作".into())
            }
            "LAN_ERROR" => Event::Error(format!("房间提示：{}", m.code.unwrap_or_default())),
            _ if !welcomed => continue,
            "LAN_QUEUE_STATE" => {
                let Some(q) = m.queue_state else { continue };
                if queue.as_ref().is_some_and(|old| old.revision > q.revision) {
                    continue;
                }
                replay.append(&mut waiting);
                queue = Some(q.clone());
                Event::Queue(q)
            }
            "LAN_HOST_STEP" if initial.is_some() => {
                if let Some(q) = &queue {
                    sender.offer(edit_message(step(q, m.track_time_seconds != Some(-1.))));
                }
                continue;
            }
            "LIVENESS_PING" => {
                send(LanMessage::new("LIVENESS_PONG"));
                continue;
            }
            "NTP_RESPONSE" => {
                let Some(i) = m.probe_group_index.filter(|i| (0..2).contains(i)) else {
                    continue;
                };
                if m.t0 != Some(sent[i as usize]) {
                    continue;
                }
                let Some(est) = clock.response(&m, received) else {
                    continue;
                };
                offset = est.offset;
                rtt = est.rtt;
                if est.synced && !synced {
                    if trace {
                        println!("LAN clock ready")
                    }
                    synced = true;
                    if initial.is_none() {
                        send(LanMessage::new("SYNC"));
                    }
                }
                Event::Clock(rtt, synced)
            }
            "LAN_HOST_PLAY" => {
                if let (Some(local), Some(media)) = (&initial, media.clone()) {
                    let path = local
                        .library
                        .iter()
                        .find(|(t, _)| {
                            Some(&t.stable_key) == m.track.as_ref().map(|t| &t.stable_key)
                        })
                        .map(|(_, info)| PathBuf::from(&info.url));
                    if let Some(task) = publishing.take() {
                        task.abort()
                    }
                    let socket = client.clone();
                    let keep = keep.clone();
                    publishing = Some(tokio::spawn(async move {
                        let file = match path {
                            Some(path) => publish(&media, path).await.ok(),
                            None => None,
                        };
                        if let Some(resource) = file.clone() {
                            let _ = keep
                                .send(source::Publication {
                                    resource,
                                    extras: vec![],
                                })
                                .await;
                        }
                        let kind = if file.is_some() {
                            "LAN_STREAM_PUBLISHED"
                        } else {
                            "LAN_STREAM_FAILED"
                        };
                        let reply = LanMessage {
                            load_generation: m.load_generation,
                            stream_resource: file,
                            ..LanMessage::new(kind)
                        };
                        if let Ok(text) = codec::encode(&reply) {
                            socket.send(text);
                        }
                    }));
                }
                continue;
            }
            "ROOM_EVENT" => {
                let Some(e) = m.event else { continue };
                if let Some(room) = e.room {
                    track = room.playback.track.clone();
                    let _ = events.send(Event::Room(room)).await;
                }
                if e.r#type != "LOAD_AUDIO_SOURCE" {
                    continue;
                }
                let (Some(rev), Some(file), Some(t)) = (
                    e.load_generation,
                    e.stream_resource.and_then(|f| f.complete_file()),
                    e.track,
                ) else {
                    break Err("需要完整本地音源");
                };
                Event::Load(rev, file, t, e.track_time_seconds.unwrap_or_default(), true)
            }
            "LAN_PAUSED_STATE" => {
                let (Some(rev), Some(file), Some(t)) = (
                    m.revision,
                    m.stream_resource.and_then(|f| f.complete_file()),
                    m.track,
                ) else {
                    break Err("需要完整本地音源");
                };
                Event::Load(
                    rev,
                    file,
                    t,
                    m.track_time_seconds.unwrap_or_default(),
                    false,
                )
            }
            "LAN_HOLD" => Event::Hold(m.revision.unwrap_or(-1)),
            "LAN_ARM_PLAYBACK" => Event::Arm(
                m.revision.unwrap_or(-1),
                m.stream_resource
                    .map(|s| s.media_id)
                    .or(m.media_id)
                    .unwrap_or_default(),
            ),
            "SCHEDULED_ACTION" => {
                let (Some(rev), Some(at), Some(action)) =
                    (m.revision, m.server_time_to_execute, m.scheduled_action)
                else {
                    continue;
                };
                Event::Plan(rev, at - offset, action)
            }
            _ => continue,
        };
        if events.send(event).await.is_err() {
            break Ok(());
        }
    };
    if let Some(task) = transfer {
        task.abort()
    }
    if let Some((stop, task)) = hosting {
        let _ = stop.send(());
        let _ = task.await;
    }
    result
}

fn endpoint(text: &str) -> Option<SocketAddr> {
    let text = text.trim();
    let addr: SocketAddr = text
        .strip_prefix("ws://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(text)
        .trim_end_matches('/')
        .trim_end_matches("/ws")
        .parse()
        .ok()?;
    (addr.port() != 0
        && match addr.ip() {
            std::net::IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
            std::net::IpAddr::V6(ip) => {
                ip.is_unique_local() || ip.is_loopback() || ip.is_unicast_link_local()
            }
        })
    .then_some(addr)
}
impl Player {
    pub(super) fn lan_action(&mut self, op: Op) {
        let s = self.shell.as_mut().unwrap();
        let lan = &mut s.lan;
        match op {
            Op::Tab(on) => {
                if lan.active() || s.room.connected() {
                    s.status = "请先退出当前房间".into();
                    return;
                }
                lan.tab = on;
                lan.browse(on)
            }
            Op::Create | Op::Join(_) => {
                if lan.active() || s.room.connected() || s.resolving {
                    return;
                }
                let name = s.room.fields[1].trim().to_owned();
                if !(1..=24).contains(&name.encode_utf16().count()) {
                    lan.note = "请输入 1–24 字昵称".into();
                    return;
                }
                let target = if let Op::Join(index) = op {
                    let (addr, key) = if let Some(i) = index {
                        let Some(r) = lan.nearby.get(i) else { return };
                        (
                            r.address.parse().ok().map(|ip| SocketAddr::new(ip, r.port)),
                            Some(r.key.clone()),
                        )
                    } else {
                        (endpoint(&s.room.fields[3]), None)
                    };
                    let Some(addr) = addr else {
                        lan.note = "请填写局域网 IP 和端口".into();
                        return;
                    };
                    Target::Peer(addr, key)
                } else {
                    let Some((a, _)) = self
                        .audio
                        .as_ref()
                        .and_then(|a| Some((a, a.queue.current()?)))
                        .filter(|(_, t)| {
                            t.source == neri_model::TrackSource::Local
                                && std::path::Path::new(&t.url).is_file()
                        })
                    else {
                        lan.note = "请先播放本地歌曲".into();
                        return;
                    };
                    Target::Host(Local::snapshot(a))
                };
                s.flush_meter(true, false);
                s.lan.launch(name, target);
                if let Some(a) = &mut self.audio {
                    a.engine.pause();
                    a.lan_seek = Some(s.lan.link.as_ref().unwrap().seek.clone())
                }
            }
            Op::Leave => {
                if let Some(mut l) = lan.link.take() {
                    if l.file.is_some() || l.previous.is_some() {
                        if let Some(a) = &mut self.audio {
                            a.engine.pause()
                        }
                        self.audio = l.previous.take()
                    }
                    if let Some(a) = &mut self.audio {
                        a.lan_seek = None;
                    }
                    lan.browse(s.page == Page::Together);
                    self.refresh();
                }
            }
            _ => {
                let Some(l) = &mut lan.link else { return };
                if !l.synced {
                    return;
                }
                lan.note.clear();
                let pos = self
                    .audio
                    .as_ref()
                    .map_or(0., |a| a.engine.position_ms() as f64 / 1000.);
                match op {
                    Op::Toggle => l.control(
                        if l.room.playback.playing || l.room.playback.play_after_preparation {
                            "PAUSE"
                        } else {
                            "PLAY_PAUSE"
                        },
                        pos,
                    ),
                    Op::Seek(delta) => l.control("SEEK", (pos + delta as f64).max(0.)),
                    Op::Permissions(seek) if l.host => {
                        let mut p = l.room.permissions;
                        if seek {
                            p.seek = !p.seek
                        } else {
                            p.play_pause = !p.play_pause
                        }
                        l.send(LanMessage {
                            permissions: Some(p),
                            ..LanMessage::new("LAN_PERMISSIONS")
                        });
                    }
                    Op::Page(page) => l.page = page,
                    _ => l.edit(op),
                }
            }
        }
    }
    pub(super) fn poll_lan(&mut self) {
        let s = self.shell.as_mut().unwrap();
        let lan = &mut s.lan;
        if !lan.active() {
            let visible = s.page == Page::Together && lan.tab;
            if !visible && lan.scan.is_some() {
                lan.browse(false)
            }
            if visible && lan.scan.is_none() && lan.note.is_empty() {
                lan.browse(true)
            }
            if let Some((_, rx)) = &lan.scan {
                while let Ok(list) = rx.try_recv() {
                    lan.nearby = list
                }
            }
            return;
        }
        let l = lan.link.as_mut().unwrap();
        loop {
            let e = match l.rx.try_recv() {
                Ok(e) => e,
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(_) => return self.lan_action(Op::Leave),
            };
            match e {
                Event::Error(text) => {
                    lan.note = text;
                    if s.smoke && lan.note != "房主未授权此操作" {
                        println!("LAN error {}", lan.note)
                    }
                }
                Event::Retry => {
                    l.synced = false;
                    l.retries += 1;
                    l.plan = None;
                    l.pending = None;
                    l.room = Default::default();
                    l.revision = -1;
                    if let Some(a) = &mut self.audio {
                        a.engine.pause()
                    }
                    lan.note = format!("连接中断，正在重连 · {}", l.retries);
                }
                Event::Queue(q) => {
                    if l.room
                        .queue
                        .as_ref()
                        .and_then(|old| old.current_id.as_ref())
                        != q.current_id.as_ref()
                    {
                        l.page = q
                            .entries
                            .iter()
                            .position(|e| Some(&e.id) == q.current_id.as_ref())
                            .unwrap_or(0)
                            / PAGE_SIZE;
                    }
                    l.page = l.page.min(q.entries.len().saturating_sub(1) / PAGE_SIZE);
                    l.room.queue = Some(q)
                }
                Event::Room(mut room) => {
                    room.queue = l.room.queue.take();
                    // HOLD also precedes LOAD. Only align an actual, settled pause here.
                    let p = &room.playback;
                    if p.revision == l.revision
                        && !p.preparing
                        && !p.playing
                        && l.room.playback.playing
                        && (l.host || l.file.is_some())
                        && let Some(a) = &mut self.audio
                    {
                        let target =
                            ((p.position_seconds * 1000.) as u64).min(a.engine.duration_ms);
                        if a.engine.position_ms().abs_diff(target) > 35 {
                            a.seek_local(target)
                        }
                    }
                    l.room = room
                }
                Event::Listening(addr) => l.addr = addr,
                Event::Clock(rtt, synced) => {
                    if synced && !l.synced && l.retries > 0 {
                        lan.note.clear()
                    }
                    l.rtt = rtt;
                    l.synced = synced
                }
                Event::Hold(rev) if rev >= l.revision => {
                    l.revision = rev;
                    l.plan = None;
                    l.pending = None;
                    if let Some(a) = &mut self.audio
                        && (l.host || l.file.is_some())
                    {
                        a.engine.pause();
                    }
                }
                Event::Load(rev, file, t, pos, ready) if rev >= l.revision => {
                    l.revision = rev;
                    l.plan = None;
                    if !l.host && file.media_id != l.media {
                        l.pending = Some((file.clone(), t, pos, ready));
                        let _ = l.tx.try_send(Command::Download(rev, file));
                        continue;
                    }
                    if l.host && file.media_id != l.media {
                        let Some((_, info)) =
                            l.catalog.iter().find(|(v, _)| v.stable_key == t.stable_key)
                        else {
                            continue;
                        };
                        if self
                            .audio
                            .as_ref()
                            .and_then(|a| a.queue.current())
                            .is_none_or(|v| v.url != info.url)
                        {
                            let Ok(mut a) = Audio::local(vec![info.clone()], 0, None, 0.) else {
                                lan.note = "无法打开房间曲目".into();
                                return self.lan_action(Op::Leave);
                            };
                            a.managed = true;
                            a.engine.pause();
                            a.engine.set_volume(s.state.volume as f32 / 100.);
                            a.lan_seek = Some(l.seek.clone());
                            if l.previous.is_none() {
                                l.previous = self.audio.take()
                            }
                            self.audio = Some(a);
                        }
                    }
                    if let Some(a) = &mut self.audio {
                        l.media = file.media_id;
                        a.engine.pause();
                        let target = (pos * 1000.) as u64;
                        if a.engine.position_ms().abs_diff(target) > 35 {
                            a.seek_local(target);
                        }
                        if ready {
                            l.reply("AUDIO_SOURCE_READY")
                        }
                    }
                }
                Event::Download(rev, tmp) if rev == l.revision => {
                    let Some((file, t, pos, ready)) = l.pending.take() else {
                        continue;
                    };
                    let track = TrackInfo {
                        id: t.stable_key,
                        title: t.name,
                        artist: t.artist,
                        album: t.album.unwrap_or_default(),
                        duration_ms: t.duration_ms.max(0) as u64,
                        source: neri_model::TrackSource::Local,
                        url: tmp.path().to_string_lossy().into_owned(),
                        cover_url: None,
                        added_at: 0,
                        sync_payload: None,
                        playlist_key: None,
                    };
                    let Ok(mut a) = Audio::local(vec![track], 0, None, 0.) else {
                        if s.smoke {
                            println!("LAN error decoder")
                        }
                        lan.note = "无法解码房间音源".into();
                        return self.lan_action(Op::Leave);
                    };
                    a.managed = true;
                    a.engine.pause();
                    a.engine.set_volume(s.state.volume as f32 / 100.);
                    let target = (pos * 1000.) as u64;
                    if a.engine.position_ms().abs_diff(target) > 35 {
                        a.seek_local(target);
                    }
                    a.lan_seek = Some(l.seek.clone());
                    if l.file.is_none() {
                        l.previous = self.audio.take()
                    }
                    self.audio = Some(a);
                    l.file = Some(tmp);
                    l.media = file.media_id;
                    if ready {
                        l.reply("AUDIO_SOURCE_READY")
                    }
                    if s.smoke {
                        println!(
                            "PASS LAN verified {} bytes SHA-256 and opened guest decoder",
                            file.byte_length
                        )
                    }
                }
                Event::Arm(rev, id) if rev == l.revision && id == l.media => {
                    l.reply("LAN_OUTPUT_READY")
                }
                Event::Plan(rev, at, action) if rev >= l.revision => {
                    l.revision = rev;
                    l.plan = Some((at, action));
                }
                _ => {}
            }
        }
        if l.synced
            && l.plan.as_ref().is_some_and(|(at, _)| now_ms() >= *at)
            && let Some(a) = &mut self.audio
            && let Some((at, action)) = l.plan.take()
        {
            let play = action.r#type == "PLAY";
            let pos = (action.track_time_seconds * 1000.
                + if play { (now_ms() - at).max(0.) } else { 0. }) as u64;
            if !play {
                a.engine.pause()
            }
            if a.engine.position_ms().abs_diff(pos) > 35 {
                a.seek_local(pos)
            }
            if play {
                a.engine.resume()
            }
            if s.smoke {
                l.sample = play.then_some((l.revision, at, action.track_time_seconds * 1000.));
                println!(
                    "LAN {} rev={} target={} late={:.1}",
                    action.r#type,
                    l.revision,
                    pos,
                    now_ms() - at
                )
            }
        }
        // Compare both decoder clocks at the same offset from the room's PLAY,
        // correcting for different UI tick times rather than comparing wall clocks.
        if let Some((rev, at, start)) = l.sample
            && now_ms() >= at + 800.
            && let Some(a) = &self.audio
        {
            l.sample = None;
            if l.synced && l.revision == rev && a.engine.is_playing {
                let elapsed = now_ms() - at;
                let ms = a.engine.position_ms();
                println!(
                    "LAN sample rev={rev} elapsed={elapsed:.1} position={ms} error={:.1}",
                    ms as f64 - start - elapsed
                );
            }
        }
    }
}
impl Shell {
    pub(super) fn lan_view(&self, a: Option<&Audio>, cx: &mut Context<Player>) -> Div {
        let lan = &self.lan;
        let card = || row().rounded_xl().p_4().bg(rgba(0x9999ad19));
        let mut root = column()
            .gap_3()
            .flex_1()
            .min_h_0()
            .id("lan-room")
            .overflow_y_scroll()
            .pb_4();
        if !lan.note.is_empty() {
            root = root.child(lan.note.clone())
        }
        if let Some(l) = &lan.link {
            let p = &l.room.playback;
            let title = p
                .track
                .as_ref()
                .map_or("正在连接…", |t| t.name.as_str())
                .to_owned();
            let pos = a.map_or(0, |v| v.engine.position_ms() / 1000);
            let playing = p.playing || p.play_after_preparation;
            root = root
                .child(
                    card()
                        .child(symbol(36, 32.))
                        .child(column().flex_1().gap_1().child(title).child(
                            div().text_sm().opacity(0.7).child(format!(
                                "{} · {:02}:{:02}  {}",
                                if !l.synced {
                                    "正在校时"
                                } else if p.preparing {
                                    "正在同步"
                                } else if playing {
                                    "正在播放"
                                } else {
                                    "已暂停"
                                },
                                pos / 60,
                                pos % 60,
                                l.addr
                            )),
                        ))
                        .child(button(
                            if l.host {
                                "结束房间"
                            } else {
                                "退出房间"
                            },
                            false,
                            Lan(Op::Leave),
                            cx,
                        )),
                )
                .child(
                    row()
                        .child(button("−10 秒", false, Lan(Op::Seek(-10)), cx))
                        .child(button(
                            if playing { "暂停" } else { "播放" },
                            true,
                            Lan(Op::Toggle),
                            cx,
                        ))
                        .child(button("+10 秒", false, Lan(Op::Seek(10)), cx)),
                )
                .when_some(l.room.queue.as_ref(), |d, q| d.child(l.queue_view(q, cx)))
                .child(
                    row()
                        .child(format!("房间成员 · {} 人", l.room.members.len()))
                        .child(div().text_sm().opacity(0.65).child(format!(
                            "{} · RTT {:.1} ms",
                            if l.synced { "已校时" } else { "校时中" },
                            l.rtt
                        ))),
                );
            for m in &l.room.members {
                root = root.child(
                    card()
                        .child(symbol(if m.host { 36 } else { 2 }, 22.))
                        .child(div().flex_1().child(m.name.clone()))
                        .child(if m.host { "房主" } else { "成员" })
                        .child(format!("{:.1} ms", m.rtt_ms)),
                );
            }
            if l.host {
                root = root.child(
                    row()
                        .child("允许成员")
                        .child(button(
                            "播放 / 暂停",
                            l.room.permissions.play_pause,
                            Lan(Op::Permissions(false)),
                            cx,
                        ))
                        .child(button(
                            "进度与队列",
                            l.room.permissions.seek,
                            Lan(Op::Permissions(true)),
                            cx,
                        )),
                )
            }
        } else {
            let t = a
                .and_then(|v| v.queue.current())
                .filter(|t| t.source == neri_model::TrackSource::Local);
            root =
                root.child(
                    row()
                        .child(button(
                            "昵称",
                            false,
                            Action::Edit(input::Kind::Room(1)),
                            cx,
                        ))
                        .child(self.room.fields[1].clone()),
                )
                .child(
                    card()
                        .child(symbol(36, 32.))
                        .child(column().flex_1().gap_1().child("创建局域网房间").child(
                            div().text_sm().opacity(0.7).child(t.map_or_else(
                                || "请先播放本地歌曲".into(),
                                |t| format!("共享播放队列中的本地音频 · {}", t.title),
                            )),
                        ))
                        .child(
                            button("创建房间", true, Lan(Op::Create), cx)
                                .when(t.is_none(), |d| d.opacity(0.45)),
                        ),
                )
                .child(row().child("附近的房间").child(
                    div().text_sm().opacity(0.65).child(if lan.scan.is_some() {
                        "● 正在扫描"
                    } else {
                        "扫描已暂停"
                    }),
                ));
            if lan.nearby.is_empty() {
                root = root.child(
                    column()
                        .items_center()
                        .py_6()
                        .gap_2()
                        .opacity(0.65)
                        .child(symbol(36, 38.))
                        .child("尚未发现附近的房间"),
                )
            }
            for (i, r) in lan.nearby.iter().enumerate() {
                root = root.child(
                    card()
                        .child(div().flex_1().child(r.name.clone()))
                        .child(format!("{}:{}", r.address, r.port))
                        .child(button("加入", true, Lan(Op::Join(Some(i))), cx)),
                );
            }
            root = root.child(
                row()
                    .child(button(
                        "输入地址",
                        false,
                        Action::Edit(input::Kind::Room(3)),
                        cx,
                    ))
                    .child(self.room.fields[3].clone())
                    .child(button("手动加入", false, Lan(Op::Join(None)), cx)),
            );
        }
        div().flex().flex_1().min_h_0().child(root)
    }
}
impl Player {
    pub(super) fn verify_lan(&mut self, role: &str, cx: &mut Context<Self>) {
        let host = role == "host";
        let s = self.shell.as_ref().unwrap();
        let lan = &s.lan;
        let link = lan.link.as_ref();
        let q = lan.queue();
        let total = if std::env::var_os("NERI_LAN_LARGE").is_some() {
            402
        } else {
            2
        };
        let rev = q.map_or(0, |q| q.revision);
        let check = |index: usize| {
            let q = q.unwrap();
            assert_eq!(q.entries.len(), total);
            assert_eq!(q.current_id.as_ref(), Some(&q.entries[index].id));
            assert_eq!(
                self.audio.as_ref().unwrap().queue.current().unwrap().title,
                q.entries[index].track.name
            );
            let bytes = serde_json::to_vec(q).unwrap();
            assert!(!String::from_utf8_lossy(&bytes).contains(".flac"));
            println!(
                "PASS LAN {role} queue rev={rev} current={index} digest={:x}",
                Sha256::digest(bytes)
            );
        };
        let playing = self.audio.as_ref().is_some_and(|a| a.engine.is_playing);
        let ms = self.audio.as_ref().map_or(0, |a| a.engine.position_ms());
        let synced = link.is_some_and(|l| {
            l.synced && l.room.members.len() == 2 && !l.media.is_empty() && l.plan.is_none()
        });
        match self.phase {
            0 => {
                assert!(
                    endpoint("ws://192.168.0.8:1234/ws").is_some()
                        && endpoint("1.1.1.1:80").is_none()
                );
                if host {
                    self.act(Action::Go(Page::Library), cx);
                    self.act(Action::Play(0), cx);
                    let a = self.audio.as_mut().unwrap();
                    a.engine.pause();
                    if total > 2 {
                        let t = a.queue.tracks[1].clone();
                        a.queue.tracks.resize(total, t);
                    }
                    assert!(a.engine.duration_ms > 14_000);
                }
                self.act(Action::Go(Page::Together), cx);
                self.act(Lan(Op::Tab(true)), cx);
                self.shell.as_mut().unwrap().room.fields[1] = if host {
                    "MateBook 主控"
                } else {
                    "GPUI 成员"
                }
                .into();
                if host {
                    self.act(Lan(Op::Create), cx)
                }
                self.phase = 1;
            }
            1 if host && link.is_some_and(|l| l.synced && !l.media.is_empty()) => {
                println!("PASS LAN created protocol v9 paused room, advertised and synced");
                self.phase = 2;
            }
            1 if !host && s.motion.settled() => {
                if let Some(index) = lan.nearby.iter().position(|r| r.name == "MateBook 主控") {
                    println!("PASS LAN mDNS discovered room");
                    self.act(Lan(Op::Join(Some(index))), cx);
                    self.phase = 2;
                }
            }
            2 if synced => {
                check(0);
                let l = link.unwrap();
                assert_eq!(l.host, host);
                println!("PASS LAN {role} two members clock RTT {:.2} ms", l.rtt);
                if !host {
                    self.act(Action::Toggle, cx)
                }
                self.phase = 3;
            }
            3 if synced && playing && ms > if host { 1800 } else { 400 } => {
                assert!(ms < 5000, "decoder missed initial playback");
                println!("PASS LAN {role} playing decoder at {ms} ms");
                if host {
                    self.audio.as_mut().unwrap().seek(10_000)
                }
                self.phase = 4;
            }
            4 if synced && playing && ms > if host { 10_400 } else { 11_800 } => {
                println!("PASS LAN {role} after seek at {ms} ms");
                if !host {
                    self.act(Action::Toggle, cx)
                }
                self.phase = 5;
            }
            5 if synced
                && !playing
                && ms > 10_000
                && s.motion.settled()
                && link.is_some_and(|l| {
                    !l.room.playback.preparing
                        && !l.room.playback.playing
                        && l.room.playback.revision == l.revision
                }) =>
            {
                assert!(
                    ms.abs_diff((link.unwrap().room.playback.position_seconds * 1000.) as u64)
                        < 100
                );
                println!("PASS LAN {role} paused at {ms} ms");
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                self.phase = 6;
            }
            6 if gpui_renderer_wgpu::FRAME.get().is_some() => {
                let (w, h, pixels) = gpui_renderer_wgpu::FRAME.get().unwrap();
                image::save_buffer(
                    format!("lan-{role}.png"),
                    pixels,
                    *w,
                    *h,
                    image::ColorType::Rgba8,
                )
                .unwrap();
                println!("PASS LAN {role} screenshot {w}x{h}");
                if host {
                    self.act(Lan(Op::Permissions(false)), cx);
                }
                self.phase = 9;
            }
            9 if link.is_some_and(|l| !l.room.permissions.play_pause) => {
                if host {
                    self.phase = 11
                } else {
                    self.act(Action::Toggle, cx);
                    self.phase = 10;
                }
            }
            10 if lan.note == "房主未授权此操作" => {
                assert!(!playing && ms > 10_000 && !link.unwrap().room.playback.playing);
                println!("PASS LAN denied guest resume after host revoked permission");
                self.act(Lan(Op::Move(1, true)), cx);
                self.phase = 11;
            }
            11 if rev == 2 => {
                check(1);
                if host {
                    self.act(Lan(Op::Permissions(true)), cx);
                }
                self.phase = 12;
            }
            12 if link.is_some_and(|l| !l.room.permissions.seek) => {
                if !host {
                    self.act(Lan(Op::Remove(0)), cx);
                }
                self.phase = 13;
            }
            13 if !host && lan.note == "房主未授权此操作" => {
                assert_eq!(rev, 2);
                println!("PASS LAN denied guest queue removal");
                link.unwrap().tx.try_send(Command::DisconnectTest).unwrap();
                self.phase = 15;
            }
            13 if host && link.is_some_and(|l| l.room.members.len() == 1) => {
                self.act(Lan(Op::Remove(0)), cx);
                self.phase = 14;
            }
            14 if host && rev == 3 => {
                assert_eq!(q.unwrap().entries.len(), total - 1);
                println!("PASS LAN host edited while guest offline");
                self.act(Lan(Op::Add(1)), cx);
                self.phase = 15;
            }
            15 if rev == 4 && synced && !playing && ms > 10_000 => {
                check(0);
                if host {
                    self.act(Lan(Op::Permissions(true)), cx)
                } else {
                    assert!(link.unwrap().retries > 0);
                    println!("PASS LAN guest reconnected and restored paused queue");
                }
                self.phase = 16;
            }
            16 if link.is_some_and(|l| l.room.permissions.seek) => {
                if !host {
                    self.act(Action::Next(true), cx)
                }
                self.phase = 17;
            }
            17 if rev == 5 && synced && playing && ms > if host { 1400 } else { 200 } => {
                check(1);
                if host {
                    self.act(Lan(Op::Select(0)), cx)
                }
                self.phase = 18;
            }
            18 if rev == 6 && synced && playing && ms > 200 => {
                check(0);
                println!("PASS LAN {role} step and select opened both decoders");
                self.phase = 7;
            }
            7 if !host || link.is_some_and(|l| l.room.members.len() == 1) => {
                self.act(Lan(Op::Leave), cx);
                assert!(!self.shell.as_ref().unwrap().lan.active());
                assert_eq!(self.audio.is_some(), host);
                println!("PASS LAN {role} left and restored local session");
                self.phase = 8;
            }
            8 => cx.quit(),
            _ => {}
        }
    }
}
