use super::Action::{Go, Mod, Preferences};
use super::*;
use neri_mod::{
    CallError, Environment, HostRequest, HttpClients, InstalledMod, Json, ModHost, Mods, Pending,
    Preview, Vault, manifest::Permission, pack::ModPackage,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    sync::{Arc, OnceLock},
};
use tokio::runtime::Runtime;

// Keep the runtime alive across page changes: it owns the sandbox and registry writer.
fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap()
    })
}
mod blocks;
mod login;
mod manage;
mod native;
use manage::{Command, Origin};
pub(super) use native::journal::Journal;
pub(super) use native::{Edit, download_finished, download_stream, probe, share, stream};
use native::{Host, Secrets};
use neri_mod::{LX_HOST, manifest::ModKind};
struct Bridge;
impl HttpClients for Bridge {
    fn client(&self, local: bool) -> Result<reqwest::Client, String> {
        let builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .referer(false)
            .connect_timeout(Duration::from_secs(15))
            .read_timeout(Duration::from_secs(60));
        let builder = if local {
            neri_platform::api::network::configure(builder, routing::direct())
        } else {
            neri_platform::api::network::configure_screened(builder, routing::direct(), |ip| {
                neri_mod::refuse_local(ip).map_err(Into::into)
            })
        };
        builder.build().map_err(|e| e.to_string())
    }
}
#[derive(Clone, Copy)]
pub(super) enum Op {
    Manage(Command),
    Form(u64, native::Edit),
    Answer(u64, bool),
    Login,
    Scan,
    Web,
    Dismiss,
    Logout,
    PlaySong(usize),
    File,
    Grant(usize),
    Install,
    Cancel,
    Detail(usize),
    Toggle,
    DisableAll,
    Remove,
    Logs,
    Open(usize),
    Source(usize),
    Back,
    Refresh,
    More,
}
use Op::*;
const SOURCES: [(&str, &str); 5] = [
    ("explore", "探索"),
    ("playlists", "歌单"),
    ("savedAlbums", "专辑"),
    ("savedArtists", "歌手"),
    ("home", "首页"),
];
struct Visit {
    controls: Option<native::PageForm>,
    tree: blocks::Tree,
    title: String,
    list_type: String,
    method: String,
    args: Value,
    body: Value,
}
impl Visit {
    fn fresh(&self) -> Self {
        Self {
            controls: None,
            tree: Default::default(),
            title: self.title.clone(),
            list_type: self.list_type.clone(),
            method: self.method.clone(),
            args: self.args.clone(),
            body: Value::Null,
        }
    }
    fn page(title: String, id: &str, params: Value) -> Self {
        Self {
            title,
            method: "page.load".into(),
            controls: None,
            tree: Default::default(),
            list_type: String::new(),
            args: json!({"page":id,"params":params,"revision":0}),
            body: Value::Null,
        }
    }
    fn source(title: String, method: &str, id: &Value) -> Self {
        let mut args = json!({"page":1});
        if !id.is_null() {
            args[if method == "exploreMore" {
                "section"
            } else {
                "id"
            }] = id.clone()
        }
        Self {
            title,
            method: format!("source.{method}"),
            controls: None,
            tree: Default::default(),
            list_type: String::new(),
            args,
            body: Value::Null,
        }
    }
    fn route(&self) -> Page {
        if self.method == "page.load" {
            Page::ModPage
        } else {
            Page::ModCollection
        }
    }
}
#[derive(Default)]
pub(super) struct Panel {
    pub(super) foreground: bool,
    listeners: native::listening::Listeners,
    pub(super) radio: Option<native::radio::Station>,
    question: Option<native::Question>,
    fading: Option<native::Fading>,
    question_id: u64,
    auth: Option<login::Scan>,
    raised: Option<std::time::Instant>,
    changes: std::collections::HashMap<String, Vec<std::time::Instant>>,
    requests: Option<tokio::sync::mpsc::Receiver<native::Request>>,
    form: Option<(
        String,
        Vec<(String, String)>,
        std::collections::BTreeMap<String, String>,
    )>,
    pub(super) service: Option<Arc<Mods>>,
    busy: bool,
    error: String,
    selected: String,
    pending: Option<(ModPackage, Preview, BTreeSet<String>)>,
    editor: Option<(Command, native::PageForm)>,
    editor_sink: input::Field,
    detail: manage::DetailState,
    logs: bool,
    stack: Vec<Visit>,
    page_epoch: u64,
    serial: u64,
    step: u8,
}
impl Panel {
    pub(super) fn management_ready(&self) -> bool {
        !self.busy && self.service.is_some()
    }
    pub(super) fn start(&mut self, smoke: bool, cx: &mut Context<Player>) {
        if self.service.is_some() || self.busy {
            return;
        }
        let base = if smoke {
            std::env::var_os("NERI_DRAG_TEST").map(PathBuf::from)
        } else {
            state_file().and_then(|p| p.parent().map(PathBuf::from))
        };
        let (Some(base), Ok(program)) = (base, std::env::current_exe()) else {
            self.error = "找不到模组目录或程序".into();
            return;
        };
        self.busy = true;
        let (tx, rx) = tokio::sync::mpsc::channel(32);
        self.requests = Some(rx);
        let task = runtime().spawn(async move {
            let env = Environment {
                directory: base.join("mods"),
                app_version: "1.0.0".into(),
                language: "zh".into(),
                host: Arc::new(Host(tx)),
                clients: Arc::new(Bridge),
                vault: Arc::new(Secrets),
            };
            let service = Mods::new(env, program, tokio::runtime::Handle::current());
            neri_platform::api::mod_media::install(Arc::new(native::Media(Arc::downgrade(
                &service,
            ))));
            service.load("zh").await;
            service
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |p, cx| {
                let panel = &mut p.shell.as_mut().unwrap().mods;
                panel.busy = false;
                match result {
                    Ok(service) => panel.service = Some(service),
                    Err(e) => panel.error = e.to_string(),
                }
                cx.notify()
            });
        })
        .detach();
    }
    fn work<T: Send + 'static>(
        &mut self,
        job: impl Future<Output = Result<T, String>> + Send + 'static,
        done: impl FnOnce(&mut Self, T) + 'static,
        cx: &mut Context<Player>,
    ) {
        self.busy = true;
        self.error.clear();
        let task = runtime().spawn(job);
        cx.spawn(async move |this, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |p, cx| {
                let m = &mut p.shell.as_mut().unwrap().mods;
                m.busy = false;
                match result {
                    Ok(value) => done(m, value),
                    Err(e) => m.error = e,
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn inspect(&mut self, input: Origin, cx: &mut Context<Player>) {
        let Some(service) = self.service.clone().filter(|_| !self.busy) else {
            return;
        };
        self.work(
            async move {
                let mut update = None;
                let bytes = match input {
                    Origin::Bytes(b) => b,
                    Origin::Link(url, expected) => {
                        update = expected;
                        manage::download(&url).await?
                    }
                    Origin::Path(path) => {
                        use std::io::Read;
                        let mut b = vec![];
                        std::fs::File::open(path)
                            .and_then(|f| f.take(32 * 1024 * 1024 + 1).read_to_end(&mut b))
                            .map_err(|e| e.to_string())?;
                        b
                    }
                };
                if bytes.len() > 32 * 1024 * 1024 {
                    return Err("模组包超过 32 MB".into());
                }
                let code = ModPackage::parse(&bytes).map_err(|e| e.to_string())?;
                let preview = service.inspect(&code).map_err(|e| e.to_string())?;
                if let Some(id) = update {
                    if preview.manifest.id != id {
                        return Err("更新包的模组标识不匹配".into());
                    }
                    if preview.unchanged {
                        return Err("当前已是此版本".into());
                    }
                }
                if let Some(error) = service.check_syntax(code.clone()).await {
                    return Err(error);
                }
                Ok((code, preview, BTreeSet::new()))
            },
            |m, v| {
                m.detail.files = false;
                m.pending = Some(v)
            },
            cx,
        )
    }
    pub(super) fn leave(&mut self) {
        self.form = None;
        self.stack.clear();
        self.page_epoch += 1;
    }
    fn load(&mut self, more: bool, cx: &mut Context<Player>) {
        let Some(v) = self.stack.last() else { return };
        let mut args = v.args.clone();
        if more {
            args["page"] = json!(args["page"].as_u64().unwrap_or(1) + 1)
        } else if v.route() == Page::ModCollection {
            args["page"] = json!(1)
        }
        let service = self.service.clone().unwrap();
        let method = v.method.clone();
        let id = self.selected.clone();
        let serial = self.serial;
        self.work(
            async move {
                let answer = service
                    .call(
                        &id,
                        &method,
                        &neri_mod::json::json(&args),
                        Duration::from_secs(30),
                        true,
                    )
                    .await
                    .map_err(|e| e.message)?;
                let mut value: Value = serde_json::from_str(answer.get()).map_err(|e| e.to_string())?;
                if method.starts_with("source.") && value.is_array(){value=json!({"items":value})}
                if method=="source.artist" && value.is_object() && service.find(&id).and_then(|m|m.contributions.source).is_some_and(|src|src.methods.iter().any(|k|k=="artistItems")){
                    let tabs=value["tabs"].as_array().cloned().unwrap_or_else(||vec![json!("songs"),json!("albums")]);
                    value["tabs"]=Value::Array(tabs.into_iter().take(16).filter_map(|tab|{
                        let key=tab.as_str().or_else(||tab["id"].as_str())?;
                        let kind=tab["type"].as_str().unwrap_or(key);
                        let label=tab["title"].as_str().unwrap_or(match kind{"albums"=>"专辑","artists"=>"歌手","playlists"=>"歌单",_=>"歌曲"});
                        Some(json!({"title":label,"id":key,"type":kind,"artistId":args["id"]}))
                    }).collect());
                }
                Ok((value, args))
            },
            move |m, (mut data, mut args)| {
                if m.serial != serial {
                    return;
                }
                let Some(v) = m.stack.last_mut() else { return };
                if v.route()==Page::ModCollection && data.is_object() {
                    let mut added=0;
                    for key in ["items", "songs", "artists", "albums", "playlists"] {
                        if more && data[key].is_null()&&v.body[key].is_array(){data[key]=json!([])}
                        if let Some(new)=data[key].as_array_mut(){
                            let mut rows=if more{v.body[key].as_array_mut().map(std::mem::take).unwrap_or_default()}else{vec![]};
                            let mut ids:HashSet<_>=rows.iter().filter_map(|item|item.get("id").cloned()).collect();
                            new.retain(|item|item.get("id").is_none_or(|id|ids.insert(id.clone())));
                            added+=new.len();
                            rows.append(new);
                            *new=rows;
                        }
                    }
                    if added==0{data["hasMore"]=json!(false)}
                    if more{
                        for key in ["title","description","detail"]{
                            if data[key].is_null(){data[key]=v.body[key].clone()}
                        }
                    }
                }
                if let Some(title) = data["title"].as_str().filter(|s| !s.is_empty()) {
                    v.title = title.into()
                }
                if v.route() == Page::ModPage {
                    if data["revision"].as_u64()<=v.args["revision"].as_u64(){return}
                    if let Err(e)=v.controls.as_mut().unwrap().refresh_page(&data,true){m.error=e.message;return}
                    m.page_epoch+=1;
                    args["revision"] = data["revision"].clone()
                }
                v.body = data;
                v.args = args;
            },
            cx,
        )
    }
    fn installed(&self) -> Vec<InstalledMod> {
        let Some(service) = &self.service else {
            return vec![];
        };
        let mut list = service.all().as_ref().clone();
        list.sort_by_key(|v| v.bundled);
        list
    }
}
impl Player {
    pub(super) fn verify_mod_settings(&mut self, cx: &mut Context<Self>) {
        let panel = &mut self.shell.as_mut().unwrap().mods;
        assert!(panel.management_ready() && panel.question_id().is_none());
        manage::verify();
        if std::env::var_os("NERI_MOD_FORM").is_some() {
            panel.open_origin(Command::Link, String::new());
            assert!(panel.typing());
            cx.notify();
        }
        println!(
            "PASS mod settings: cancel disable-all, HTTPS validation, form edits and quality fallback"
        );
    }

    fn visit_mod(&mut self, mut v: Visit, cx: &mut Context<Self>) {
        let panel = &mut self.shell.as_mut().unwrap().mods;
        if panel.busy || panel.stack.len() >= 32 {
            return;
        }
        panel.serial += 1;
        panel.page_epoch += 1;
        if let Some(f) = panel.stack.last().and_then(|v| v.controls.as_ref()) {
            f.visible(false)
        }
        v.args["view"] = json!(panel.serial);
        if v.route() == Page::ModPage {
            v.controls = Some(native::PageForm::standalone(
                panel.service.clone().unwrap(),
                panel.selected.clone(),
                panel.serial as u64,
                v.tree.clone(),
            ));
        }
        let route = v.route();
        panel.stack.push(v);
        panel.load(false, cx);
        self.act(Go(route), cx)
    }
    pub(super) fn mod_action(&mut self, op: Op, cx: &mut Context<Self>) {
        let smoke = self.shell.as_ref().unwrap().smoke;
        if let Op::Answer(id, yes) = op {
            return self.answer_mod(id, yes, cx);
        }
        let m = &mut self.shell.as_mut().unwrap().mods;
        if let Op::Form(id, edit) = op {
            if m.edit_dialog(id, edit) {
                self.answer_mod(id, true, cx)
            }
            cx.notify();
            return;
        }
        let Some(service) = m.service.clone().filter(|_| !m.busy) else {
            return;
        };
        m.error.clear();
        let id = m.selected.clone();
        m.form = None;
        if matches!(
            self.shell.as_ref().unwrap().field.kind,
            Some(input::Kind::ModLogin(_))
        ) {
            self.shell.as_mut().unwrap().field = Default::default()
        }
        let m = &mut self.shell.as_mut().unwrap().mods;
        let current = service.find(&id);
        m.auth = None;
        match op {
            Manage(command) => m.command(command, service, current, cx),
            Answer(..) | Form(..) => unreachable!(),
            Scan => m.scan(service, id, cx),
            Web => m.web(service, id, smoke, cx),
            Dismiss => {}
            Login => {
                if let Some(login) = current.and_then(|v| v.contributions.source?.login) {
                    m.form = Some((
                        id,
                        login.fields.into_iter().map(|f| (f.key, f.title)).collect(),
                        Default::default(),
                    ));
                    if m.form.as_ref().unwrap().1.is_empty() {
                        self.mod_login(0, String::new(), cx)
                    } else {
                        self.act(super::Action::Edit(input::Kind::ModLogin(0)), cx)
                    }
                }
            }
            Logout => m.work(
                async move {
                    service
                        .logout(&id)
                        .await
                        .map_err(|_| "退出失败".to_string())
                },
                |_, _| {},
                cx,
            ),
            PlaySong(i) => {
                let mut tracks = vec![];
                let mut selected = None;
                for (row, t) in m.songs() {
                    if i == row || (i == usize::MAX && selected.is_none()) {
                        selected = Some(tracks.len())
                    }
                    tracks.push(t);
                }
                if let Some(index) = selected {
                    self.play_set(tracks, index, false, cx)
                }
            }
            File => {
                let paths = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("安装模组".into()),
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = paths.await
                        && let Some(path) = paths.into_iter().next()
                    {
                        let _ = this.update(cx, |p, cx| {
                            p.shell
                                .as_mut()
                                .unwrap()
                                .mods
                                .inspect(Origin::Path(path), cx)
                        });
                    }
                })
                .detach()
            }
            Grant(i) => {
                if let Some((_, preview, grants)) = &mut m.pending {
                    if let Some(key) = preview.new_permissions.get(i)
                        && !grants.remove(key)
                    {
                        grants.insert(key.clone());
                    }
                } else if let Some(item) = current
                    && let Some(p) = item
                        .manifest
                        .permissions
                        .get(i)
                        .and_then(|k| Permission::find(k))
                {
                    service.set_granted(&id, p, !item.grants.contains(p.id()))
                }
            }
            Install => {
                if let Some((code, _, grants)) = m.pending.take() {
                    m.work(
                        async move { service.install(code, grants).await.map_err(|e| e.message) },
                        |m, v| m.select(v.id()),
                        cx,
                    )
                }
            }
            Cancel => {
                if m.pending.take().is_none() {
                    m.select("")
                }
            }
            Detail(i) => {
                if let Some(v) = m.installed().get(i) {
                    m.select(v.id());
                }
            }
            Toggle => {
                if let Some(v) = current {
                    m.work(
                        async move {
                            service.set_enabled(&id, !v.switched_on()).await;
                            Ok(())
                        },
                        |_, _| {},
                        cx,
                    )
                }
            }
            DisableAll => m.ask_disable(),
            Remove => {
                if let Some(v) = current.filter(|v| !v.bundled) {
                    m.ask(
                        Command::Uninstall,
                        "确认卸载",
                        &format!("卸载「{}」并删除其数据？", v.manifest.name),
                    )
                }
            }
            Logs => m.logs = !m.logs,
            Open(i) => {
                if let Some(v) = current
                    && let Some(p) = v.contributions.pages.get(i)
                {
                    self.visit_mod(Visit::page(p.title.clone(), &p.id, json!({})), cx)
                }
            }
            Source(i) => {
                if let Some((method, title)) = SOURCES.get(i) {
                    self.visit_mod(Visit::source(title.to_string(), method, &Value::Null), cx)
                }
            }
            Back => {
                m.stack.pop();
                m.page_epoch += 1;
                if let Some(route) = m.stack.last().map(Visit::route) {
                    self.act(Go(route), cx)
                } else {
                    self.act(Preferences(settings::Tab::Mods), cx)
                }
            }
            Refresh | More => m.load(matches!(op, More), cx),
        }
    }
}

fn card() -> Div {
    column()
        .flex_none()
        .rounded_xl()
        .bg(rgba(0x9999aa16))
        .p_4()
        .gap_2()
}
fn text(v: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|k| v[*k].as_str().filter(|s| !s.is_empty()))
        .unwrap_or_default()
        .chars()
        .take(2048)
        .collect()
}
fn link(v: &Value, kind: &str) -> Option<Visit> {
    let target = &v["open"];
    if kind == "tabs" && !v["artistId"].is_null() {
        let mut visit = Visit::source(text(v, &["title"]), "artistItems", &v["artistId"]);
        visit.args["tab"] = v["id"].clone();
        visit.list_type = text(v, &["type"]);
        return Some(visit);
    }
    for key in ["playlist", "album", "artist", "section"] {
        let item = if target[key].is_object() {
            &target[key]
        } else if kind == format!("{key}s") && (key != "section" || v["more"] == true) {
            v
        } else {
            continue;
        };
        if !item["id"].is_null() {
            let mut visit = Visit::source(
                text(item, &["title", "name"]),
                if key == "section" { "exploreMore" } else { key },
                &item["id"],
            );
            if key == "section" {
                visit.list_type = item["type"].as_str().unwrap_or("playlists").into()
            }
            return Some(visit);
        }
    }
    let page = target.as_str().or_else(|| target["page"].as_str())?;
    Some(Visit::page(
        text(v, &["title", "text"]),
        page,
        target["params"].clone(),
    ))
}
fn entries(
    mut root: Div,
    data: &Value,
    kind: &str,
    depth: u8,
    probe: bool,
    limit: &mut usize,
    cx: &Context<Player>,
) -> Div {
    if depth > 6 {
        return root;
    }
    let Some(items) = data.as_array() else {
        return root;
    };
    for (i, item) in items.iter().enumerate() {
        if *limit == 0 {
            break;
        }
        *limit -= 1;
        let ty = item["type"].as_str().unwrap_or(if kind == "sections" {
            "playlists"
        } else {
            kind
        });
        let title = text(item, &["title", "name", "text", "label"]);
        let detail = text(
            item,
            &["artist", "subtitle", "detail", "description", "creator"],
        );
        let next = link(item, kind);
        let mut line = row().flex_none().px_3().py_2().rounded_lg();
        if kind == "songs" {
            line = line.child(caption(format!("{:02}", i + 1))).when(
                depth == 0 && !item["id"].is_null(),
                |d| {
                    d.cursor_pointer()
                        .hover(|d| d.bg(rgba(0x9999aa26)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |p, _, _, cx| p.act(Mod(PlaySong(i)), cx)),
                        )
                },
            )
        }
        if let Some(next) = next {
            if kind == "playlists" && i == 0 && probe {
                line = line.relative().child(
                    canvas(
                        |_, _, _| (),
                        |b: Bounds<Pixels>, _, _, _| {
                            println!(
                                "TINT_READY {} {}",
                                f32::from(b.origin.x) + 40.,
                                f32::from(b.origin.y) + 18.
                            )
                        },
                    )
                    .absolute()
                    .inset_0()
                    .size_full(),
                );
            }
            line = line
                .cursor_pointer()
                .bg(rgba(0x9999aa17))
                .hover(|d| d.bg(rgba(0x9999aa32)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |p, _, _, cx| p.visit_mod(next.fresh(), cx)),
                )
                .child(symbol(52, 22.));
        }
        if !title.is_empty() || !detail.is_empty() {
            let mut label = column().min_w_0().flex_1().gap_1().child(title);
            if matches!(ty, "hero" | "heading" | "title") {
                label = label.font_weight(FontWeight::BOLD).text_size(px(23.))
            }
            if !detail.is_empty() {
                label = label.child(caption(detail))
            }
            line = line.child(label);
            if let Some(ms) = item["durationMs"].as_u64() {
                line = line.child(caption(format!("{}:{:02}", ms / 60000, ms / 1000 % 60)))
            }
            root = root.child(line)
        }
        for key in ["blocks", "items", "songs", "playlists", "artists", "albums"] {
            if item[key].is_array() {
                root = entries(
                    root,
                    &item[key],
                    if key == "items" { ty } else { key },
                    depth + 1,
                    probe,
                    limit,
                    cx,
                )
            }
        }
    }
    root
}
impl Panel {
    pub(super) fn screen(&self, focus: FocusHandle, shown: bool, cx: &mut Context<Player>) -> Div {
        let mut root = column().flex_1().min_h_0().px_6().gap_3().child(
            row()
                .child(icon_button(42, false, Mod(Back), cx))
                .child(self.selected.clone())
                .child(button("刷新", false, Mod(Refresh), cx)),
        );
        let Some(v) = self.stack.last() else {
            return root;
        };
        let data = &v.body;
        root = self.status(
            root.child(
                card()
                    .child(
                        div()
                            .text_size(px(30.))
                            .font_weight(FontWeight::BOLD)
                            .child(v.title.clone()),
                    )
                    .child(caption(text(data, &["description", "detail", "subtitle"]))),
            ),
        );
        let mut body = column().gap_2().pb_6();
        let mut limit = 500;
        let kind = match v.method.as_str() {
            "source.playlists" => "playlists",
            "source.savedAlbums" => "albums",
            "source.savedArtists" => "artists",
            "source.playlist" | "source.album" => "songs",
            "source.home" | "source.explore" => "sections",
            "source.exploreMore" | "source.artistItems" => v.list_type.as_str(),
            _ => "items",
        };
        let probe = self.step == 6 && v.route() == Page::ModPage;
        if kind == "songs" && self.songs().next().is_some() {
            body = body.child(row().child(button("播放全部", true, Mod(PlaySong(usize::MAX)), cx)))
        }
        body = entries(body, data, kind, 0, probe, &mut limit, cx);
        for key in [
            "blocks",
            "items",
            "songs",
            "albums",
            "artists",
            "playlists",
            "tabs",
        ] {
            if key == "blocks"
                && v.route() == Page::ModPage
                && let Some(form) = &v.controls
            {
                form.visible(shown && self.question.is_none());
                body = body.child(
                    form.content(
                        self.page_epoch | (1 << 63),
                        &self.selected,
                        focus.clone(),
                        matches!(self.step, 42 | 43),
                        self.question.is_some(),
                        Some(probe),
                        cx,
                    )
                    .0,
                );
                limit = limit.saturating_sub(data[key].as_array().map_or(0, Vec::len));
                continue;
            }
            body = entries(
                body,
                &data[key],
                if key == "items" { kind } else { key },
                0,
                probe,
                &mut limit,
                cx,
            );
        }
        if !self.busy && self.error.is_empty() && limit == 500 {
            body = body.child(caption("暂无内容"))
        }
        if limit == 0 {
            body = body.child(caption("仅显示前 500 项"))
        } else if data["hasMore"] == true {
            body = body.child(row().child(button("加载更多", false, Mod(More), cx)))
        }
        root.child(
            div()
                .id(("mod-body", self.serial as usize))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(body),
        )
    }
}

const SAMPLE: &str = r#"/**
 * @neri 1
 * @id org.neriplayer.native-demo
 * @name 城市漫游
 * @version 1.0.0
 * @author NeriPlayer
 * @description 本地测试 · 由沙箱返回页面和分批加载的歌单。
 * @permission ui.page
 * @permission source
 * @permission network 127.0.0.1:PORT
 * @permission network 127.0.0.1:TLSNUM
 * @permission network.lan
 * @permission account
 * @permission player.read
 * @permission player.control
 * @permission player.volume
 * @permission library.read
 * @permission history.read
 * @permission ui.home
 * @permission audio.read
 * @permission library.write
 * @permission ui.dialog
 * @permission downloads
 * @permission downloads.read
 * @permission downloads.write
 * @permission platform.read
 * @permission platform.write
 */
let scans=0
let frames=[],stopListen,revokedCount
let finished=0
neri.on('download.finished',({song})=>{if(song.id==='fixture')finished++})
let formClosed=0,formTicks=0
let revokedCleanup=0,revokedTicks=0
neri.ui.page({id:'guide',title:'漫游指南',description:'打开城市歌单',load:(_,page)=>{
 if(FORMTEST){
   page.cleanup(()=>{if(page.closed)formClosed++})
   if(formClosed)return [{type:'text',text:'clean'+formClosed}]
   page.interval(50,()=>formTicks++)
   let region='',enabled=false,latest=''
   const city={type:'input',id:'city',title:'城市关键词',
     onChange:async value=>{
       latest=value
       if(value==='la')await page.show(layout(true))
       await page.update('status',{text:'搜索 · '+value})
     },
     onSubmit:async value=>{
       if(enabled&&region==='west'&&latest===value&&value==='lake'&&formTicks>0)
         await page.update('status',{text:'已提交 · '+value})
     }}
   const zone={type:'tabs',id:'zone',title:'区域',options:[{title:'东岸',value:'east'},{title:'西岸',value:'west'}],onChange:v=>{region=v}}
   const layout=flip=>[
     {type:'view',style:{padding:16,gap:14,corner:20,color:'surfaceContainer'},items:[
       {type:'grid',columns:2,gap:16,items:flip?[zone,city]:[city,zone]},
       {type:'switch',id:'enabled',title:'仅查看已收藏',onChange:v=>{enabled=v}},
       {type:'text',id:'status',text:'输入城市关键词'}
     ]}
   ]
   return layout(false)
 }
 if(GALLERYTEST){
   let state=0
   const status=async(p,n,label)=>{
     if(n!==state+1)throw Error('gesture sequence')
     state=n
     await p.update('status',{text:label})
   }
   return [
     {type:'view',layout:'row',style:{gradient:{colors:['primary','#7667CE','tertiary'],angle:25},corner:22,padding:16,align:'center',gap:16},items:[
       {type:'icon',icon:'Album',size:52,color:'onPrimary',style:{rotate:-14,offset:[2,0]}},
       {type:'text',text:'这一周 · 城市漫游',size:24,color:'onPrimary',weight:700}
     ]},
     {type:'view',id:'spring',animate:true,style:{width:320,offset:[48,0],rotate:8,corner:20,padding:16,color:'surfaceContainer'},items:[{type:'text',id:'status',text:'点我'}],onClick:async p=>{
       await p.update('spring',{style:{scale:1.04,rotate:-3,offset:[24,0],corner:44,color:'tertiaryContainer'}})
       await status(p,1,'左右滑一滑')
     }},
     {type:'list',items:[{title:'清晨列车',icon:'MusicNote',menu:[{title:'置顶',icon:'Star',onClick:p=>status(p,4,'已置顶')},{title:'已下载',enabled:false,onClick:()=>{state=-1}}],
       swipe:{start:{title:'收藏',onClick:p=>status(p,2,'已收藏')},end:{title:'移除',style:'danger',onClick:p=>status(p,3,'已移除')}}}]},
     {type:'grid',columns:2,items:[
       {type:'chart',kind:'area',unit:' 分钟',labels:['一','二','三','四','五','六','日'],series:[{title:'本周',values:[32,48,20,65,40,96,72]},{title:'上周',values:[28,30,44,35,52,60,58]}]},
       {type:'chart',kind:'donut',center:'6 小时',items:[{title:'流行',value:46},{title:'摇滚',value:27},{title:'电子',value:18},{title:'古典',value:9}]}
     ]},
     {type:'chart',kind:'line',height:80,labels:Array.from({length:31},(_,i)=>`12月${i+1}日`),series:[{values:[-2,0,3,-1,2]},{values:[2]}]}
   ]
 }
 if(BLOCKTEST){
   let next=2
   return [
    {type:'grid',columns:2,gap:16,items:[
     {type:'view',layout:'row',style:{corner:20,padding:16,gap:14,color:'primaryContainer',align:'center'},onClick:async p=>{
       await p.update('status',{text:'已收藏 · 继续探索'})
     },items:[
       {type:'icon',size:46,icon:{layers:[{path:'M12 1L23 12L12 23L1 12Z',color:'#5465D9'},{path:'M9 7L17 12L9 17Z',color:'#FFFFFF'}]}},
       {type:'view',style:{gap:4,weight:1},items:[{type:'text',style:'title',text:'城市漫游'},{type:'text',id:'status',style:'caption',text:'点击收藏'}]}
     ]},
     {type:'view',layout:'row',style:{corner:20,padding:12,gap:14,color:'surfaceContainer',align:'center'},items:[
       {type:'image',url:'http://127.0.0.1:PORT/art.png',ratio:1,style:{width:64}},
       {type:'text',style:'title',text:'沿途的风景'}
     ]}
    ]},
    {type:'heading',text:'推荐电台',detail:'按时间探索'},
    {type:'list',items:[{title:'清晨列车',detail:'06:00',icon:'MusicNote'}],more:async n=>{
      if(n!==next++)throw Error('wrong cursor')
      return {items:[{title:n===2?'午后阳光':'夜色航线',detail:n===2?'14:00':'21:00',icon:n===2?'Album':'Star'}],hasMore:n===2}
    }}
   ]
 }
 const blocks=[
 {type:'hero',title:'沿途的风景',subtitle:'城市漫游 · 今日推荐'},
 {type:'text',id:'hint',text:'加载中…'},
 {type:'playlists',items:[{id:'day',title:'清晨列车',description:'早班车上的窗景'},{id:'night',title:'夜色航线',description:'灯火与远方'}]}
 ]
 const stop=page.interval(220,async()=>{
   stop()
   await page.show(blocks)
   await page.update('hint',{text:'选择一张歌单，查看曲目。'})
 })
 return blocks
}})
neri.source({name:'城市电台',playlists:async()=>{
   await neri.player.pause()
   if((await neri.player.current()).playing) throw Error('pause')
   await neri.player.setSpeed(1.25)
   await neri.player.setShuffle(true)
   await neri.player.setRepeat('one')
   const p=await neri.player.current()
   if(!p.shuffle||p.speed!==1.25) throw Error('mode')
   await neri.player.setSpeed(1)
   await neri.player.setShuffle(false)
   await neri.player.setRepeat('off')
   const vol=await neri.player.volume()
   const capped=await neri.player.setVolume(1)
   if(capped>vol+0.101||await neri.player.setVolume(1)!==capped)throw Error('volume')
   await neri.player.setVolume(vol)
   await neri.player.play()
   if(!(await neri.player.current()).playing) throw Error('play')
   return [{id:'day',title:'清晨列车'}]
 },
 login:{fields:[{key:'code',title:'访问码',type:'password'}],submit:({code})=>({name:'本地测试',session:{token:code}}),
 qr:{create:()=>({text:'https://example.org/fixture',ticket:{n:7},hint:'使用手机扫描登录城市电台'}),
 check:async t=>{
   if(t.n!==7)throw Error('ticket')
   if(++scans===1)return 'expired'
   if(scans===2)return 'waiting'
   if(scans===3)return 'scanned'
   const songs=(await neri.player.queue()).items
   if(songs.length<2)throw Error('queue')
   const id=await neri.library.create('临时歌单',songs.slice(0,2))
   await neri.library.reorder(id,[songs[1]])
   if((await neri.library.songs(id))[0].id!==songs[1].id)throw Error('order')
   await neri.library.remove(id,[songs[1]])
   if(await neri.library.add(id,[songs[1]])!==1)throw Error('add')
   return {name:'扫码测试',session:{token:'qr-session'}}
 }},
 web:{url:'https://127.0.0.1:TLSNUM/login',done:['account'],finish:({cookies,url,userAgent})=>{
   if(!cookies.account||cookies.other||!url.endsWith('/login')||!userAgent)throw Error('scope')
   return {name:'网页登录测试',session:{token:cookies.account}}
 }}},
 radio:async({recent,song:seed})=>{
   if(seed)await new Promise(r=>setTimeout(r,700))
   const song=id=>({id,title:'城市漫游 '+id,artist:'城市电台',album:'旅程'})
   if(recent.length&&recent[0].id!=='r1')throw Error('recent')
   return (recent.length?['r2','r3','r4','r5']:['r1','r1','r2']).map(song)
 },
 url:async(song,quality,request)=>{
   const base='http://127.0.0.1:PORT/media/'
   const headers={'Authorization':'Bearer fixture','Cookie':'fixture=1','X-Kind':request.reason,
     'Referer':'https://fixture.example/','Range':'bytes=1-2','Host':'forged.example',
     'X-Bad':'line\nbreak','X-Huge':'x'.repeat(4097)}
   if(song.id==='fixture'&&request.reason==='download')return {url:base+'blocked',headers,
     urls:['loop','scheme','userinfo','download','download'].map(k=>base+k)}
    const session=await neri.account.session()
    if(song.id==='r1'&&session?.token)return {url:base+'play',headers}
   if(!session?.token||song.id!=='day20')throw Error('session')
   const state=await neri.player.current()
   const queue=await neri.player.queue()
   if(typeof state.playing!=='boolean'||!queue.items.length||JSON.stringify(queue).includes('/tmp/'))throw Error('bridge')
   let denied=false
   try{await neri.player.pause()}catch(e){denied=true}
   if(!denied)throw Error('control')
   return {url:base+'play#old',headers}
 },
 savedArtists:async page=>{
   if(page>=60){
     const h=neri.history,l=neri.library,p=neri.player
     const a={platform:'netease',kind:'artist',id:'123456',title:'城市电台'}
     if(page===60){
       if(!neri.has('audio.listen')||(await neri.audio.listenState()).reason!=='idle')throw Error('availability')
       stopListen=neri.audio.listen({bands:12,waveform:64,fps:15},f=>frames.push(f))
       for(const call of [()=>neri.audio.listenState(),()=>neri.ui.homeSections(),()=>h.summary(),()=>l.save(a),()=>l.saved(),()=>p.startRadio()]){
         let failed=false
         try{await call()}catch{failed=true}
         if(!failed)throw Error('permission')
       }
     }else if(page===61){
       const sections=await neri.ui.homeSections()
       if(frames.length||sections.map(x=>x.id).join()!=='feed,spotlight,continue,library'||sections[0].visible||!sections[1].title)throw Error('international')
       await l.save(a)
       await l.save(a)
       if(!(await l.isSaved(a))||(await l.saved('artist')).filter(x=>x.id===a.id).length!==1)throw Error('save')
       await l.unsave(a)
       if(await l.isSaved(a))throw Error('unsave')
       await l.save(a)
       if(await p.radio()!=='off')throw Error('initial')
       await p.startRadio()
     }else if(page===63){
       let denied=false
       try{await neri.audio.listenState()}catch{denied=true}
       if(!denied)throw Error('revoke')
       revokedCount=frames.length
     }else if(page===64){
       if(frames.length!==revokedCount)throw Error('late frames')
     }else if(page===65){
       if(frames.length<=revokedCount)throw Error('no resume')
       stopListen()
       if((await neri.audio.listenState()).reason!=='idle')throw Error('unsubscribe')
     }else{
       const sections=await neri.ui.homeSections()
       if(sections.map(x=>x.id).join()!=='radar,continue,trending,recommended,bilibili,library'||!sections.every(x=>x.visible&&x.title))throw Error('domestic')
       if(!(await neri.audio.listenState()).live||frames.length<2||
          !frames.some(f=>f.positionMs>0&&f.level>0&&Number.isFinite(f.beat)&&f.bands.length===12&&f.bands.some(v=>v>0)&&f.waveform.length===64&&f.waveform.some(v=>v!==0)))throw Error('PCM')
       await p.pause()
       if((await neri.audio.listenState()).reason!=='paused')throw Error('not paused')
       await p.play()
       const t=await h.summary({days:1})
       if(!t.listenMs||t.hours.reduce((x,y)=>x+y,0)!==t.listenMs||t.weekdays.reduce((x,y)=>x+y,0)!==t.listenMs)throw Error('stats')
       for(const k of ['artists','albums','records','songs','days']){
         const rows=await h[k]({sort:'recent',limit:1})
         if(!rows.items.length||JSON.stringify(rows).includes('/tmp/'))throw Error(k)
         if(rows.next&&!((await h[k]({after:rows.next})).items.length))throw Error('after')
       }
       if(!(await h.of({id:'r1',source:'org.neriplayer.native-demo'}))?.listenMs)throw Error('lookup')
       if(await p.radio()!=='playing'||(await p.queue()).items.length!==5)throw Error('append')
       await p.stopRadio()
       if(await p.radio()!=='off')throw Error('stop')
       await p.startRadio({id:'r1',title:'电台'})
     }
     return [{id:'ok',name:'ok'}]
   }
   if(page>=11){
     const d=neri.downloads,p=neri.platform
     const song={source:'org.neriplayer.native-demo',id:'fixture',title:'Fixture',artist:'Probe'}
     const cloud={source:'netease',id:'42',title:'Probe'}
     const denied=async run=>{try{await run()}catch{return true}return false}
      if(page===11){
       const cases=MATCHCASES
       for(const [w,items,expected] of cases){
         const got=await neri.songs.closest(w,items)
         if(expected===null?got!==null:!got||got.index!==expected.index||got.score!==expected.score||got.sure!==expected.sure)throw Error('closest '+w.title)
       }
       if(!await denied(()=>neri.songs.closest({},[])))throw Error('empty title')
       if(await neri.songs.closest(cloud,[...Array(200).fill({title:'XYZ'}),cloud])!==null)throw Error('limit')
       for(const run of [()=>p.list(),()=>p.setLiked('netease',cloud,true),()=>d.list(),()=>d.start(song)])
         if(!await denied(run))throw Error('permission')
     }else if(page===12){
       const names=await p.list()
       if(names.length!==3||names.some(n=>n.signedIn)||!(await p.offers('netease')).includes('daily'))throw Error('platform list')
        if(!(await p.match('netease',cloud)).sure||!await denied(()=>p.playlists('netease')))throw Error('platform match')
       const mixed=await p.match('netease',[cloud,song,cloud])
       if(!mixed[0].sure||!mixed[1].error||!mixed[2].sure)throw Error('mixed match')
       if(await d.has(song)||!await denied(()=>d.start({...song,source:'org.other.demo'})))throw Error('isolation')
       if(await d.start([song,song])!==1)throw Error('enqueue')
     }else{
       const result=await d.list({query:'fixture',limit:1})
       if(finished!==1||!await d.has(song)||result.songs!==1||result.items[0].song.id!==song.id||
          result.sizeBytes<=0||JSON.stringify(result).includes('/tmp/'))throw Error('download event or listing')
       if(await d.start(song)!==0||await d.delete(song)!==1||await d.has(song))throw Error('download delete')
     }
     return [{id:'ok',title:'verified'}]
   }
   if(page===8){
     try{await neri.ui.dialog({title:'授权变更',blocks:p=>{
       p.cleanup(()=>{if(p.closed)revokedCleanup++})
       p.interval(40,()=>revokedTicks++)
       return ['等待撤销权限']
     }})}catch{}
     return []
   }
   if(page===9){
     const ticks=revokedTicks
     await new Promise(r=>setTimeout(r,180))
     if(ticks<1||ticks!==revokedTicks||revokedCleanup!==1)throw Error('revoked view still alive')
     return [{id:'released',name:'已清理'}]
   }
   if(page>=4){
     let cleaned=0,ticks=0,closed=false,changed=false,attempts=0
     const blocks=p=>{
       p.cleanup(()=>{cleaned++;closed=p.closed})
       p.interval(35,()=>ticks++)
       if(page===10)return [{type:'view',style:{gap:8},items:[
         {type:'text',id:'result',text:'尚未加载'},
         {type:'list',items:[],more:async n=>{
           if(n!==2)throw Error('cursor moved')
           if(++attempts===1)throw Error('retry fixture')
           return [{title:'西湖夜游',icon:'Star',onClick:async()=>{
             await p.update('result',{text:'路线已选'})
             await p.back({picked:'lake'})
           }}]
         }}
       ]}]
       if(page===5)return [{type:'switch',title:'收藏这次漫游',id:'save'}]
       if(page===6)return [{type:'button',title:'带结果返回',onClick:()=>p.back({route:9})}]
       const list=[
         {type:'select',id:'city',title:'城市',value:1,options:[{title:'上海',value:1},{title:'杭州',value:2}],
           onChange:async v=>{
             if(v!==2)throw Error('wrong city')
             await p.update('info',{text:'杭州 · 西湖夜游'})
             await p.update('route',{enabled:true})
             changed=true
           }},
         {type:'text',id:'info',text:'请选择城市'},
         {type:'button',id:'route',title:'生成路线',enabled:false,onClick:()=>p.show([
           {type:'text',text:'杭州 · 西湖夜游'},
           {type:'view',items:[{type:'grid',columns:1,items:[
             {type:'switch',id:'night',title:'夜间模式',value:true},
             {type:'input',id:'note',title:'备注'}
           ]}]}
         ])}
       ]
       return [{type:'view',items:[list[0],list[1]]},list[2]]
     }
     let a
     try{a=await neri.ui.dialog({title:'城市漫游',blocks})}catch(e){
       if(page===7&&!ticks&&!cleaned)return [{id:'denied',name:'无权限'}]
       throw e
     }
     await new Promise(r=>setTimeout(r,90))
     const before=ticks
     await new Promise(r=>setTimeout(r,130))
     if(!closed||cleaned!==1||before!==ticks||!ticks)throw Error('cleanup '+[closed,cleaned,before,ticks])
     if(page===4&&(!changed||a?.night!==true||a?.note!=='lake'||'city' in a))throw Error('page values')
     if(page===5&&a!==null)throw Error('not cancelled')
     if(page===6&&a?.route!==9)throw Error('back')
     if(page===10&&(a?.picked!=='lake'||attempts!==2))throw Error('paged result')
     return [{id:'clean'+page,name:'清理完成'}]
   }
   if(page===1){
     try{await neri.ui.dialog('未授权')}catch{return [{id:'denied',name:'拒绝'}]}
     throw Error('permission')
   }
   if(page===2){
     let bad=false
     try{await neri.ui.dialog({title:'重复',fields:['a','a'].map(key=>({key,title:key,type:'text'}))})}catch{bad=true}
     if(!bad)throw Error('duplicate')
     if(await neri.ui.dialog({title:'放弃编辑？',confirm:'继续'})!==null)throw Error('cancel')
     try{await neri.ui.dialog('取消后禁止继续弹窗')}catch{return [{id:'cancelled',name:'取消'}]}
     throw Error('reprompt')
   }
   const pick=await neri.ui.dialog({title:'选择城市',style:'sheet',items:[{title:'华东',type:'heading'},{title:'上海',value:{id:31}}]})
   if(pick?.id!==31)throw Error('item')
   const result=await neri.ui.dialog({title:'城市漫游',fields:[
     {key:'name',type:'text',title:'歌单名'},
     {key:'auto',type:'switch',title:'自动播放'},
     {key:'mode',type:'select',title:'模式',options:['日间','夜间']},
     {key:'gain',type:'slider',title:'增益',min:0,max:10,step:1},
     {key:'tags',type:'choice',title:'风格',multiple:true,min:2,max:2,options:[{title:'民谣',value:1},{title:'爵士',value:2},{title:'摇滚',value:3}]}
   ],buttons:[{title:'保存',value:7},{title:'清除',tone:'danger'}]})
   const a=result?.values
   if(result?.button!==7||a.name!=='gpui'||!a.auto||a.mode!=='夜间'||a.gain!==5||JSON.stringify(a.tags)!=='[1,2]')throw Error('form '+JSON.stringify(result))
   let stopped=false
   const progress=neri.ui.progress({title:'整理歌单',onCancel:()=>{stopped=true}})
   progress.update(0.6,'已完成 3 / 5')
   for(let i=0;i<100&&!stopped;i++)await new Promise(r=>setTimeout(r,50))
   if(!stopped||progress.update(1))throw Error('progress')
   return [{id:'done',name:'完成'}]
 },
 savedAlbums:async()=>{
   if(FORMTEST)return [{id:'test',title:'closed'+formClosed}]
   if((await neri.account.session())?.token==='qr-session'){
     const list=(await neri.library.playlists()).find(p=>p.title==='临时歌单')
     await neri.library.delete(list.id)
     if((await neri.library.playlists()).some(p=>p.id===list.id))throw Error('not removed')
   }
   return [{id:'test',title:(await neri.account.session())?.token?'yes':'no'}]
 },
 explore:()=>[{id:'local',title:'本地歌手',type:'artists',more:true,items:[{id:'radio',name:'城市电台'}]}],
 exploreMore:(section,page)=>section==='local'?[{id:'radio',name:'城市电台'}]:[],
 artist:id=>({name:'城市电台',tabs:[{id:'records',type:'albums',title:'录音室专辑'}]}),
 artistItems:(id,tab,page)=>id==='radio'&&tab==='records'?[{id:'train',title:'列车日记'}]:[],
 album:(id,page)=>id==='train'?[{id:'sunrise',title:'日出',artist:'城市电台'}]:[],
 playlist:(id,page)=>({
 description:'城市电台 · '+id,
 items:(page===1?[]:[{id:id+'11',title:'站台'}]).concat((page===1?['晨雾','站台']:['山间来信','远岸']).map((title,i)=>({id:id+page+i,title,artist:'城市电台',durationMs:123000+i*8000}))),hasMore:page===1
})})
"#;
impl Player {
    pub(super) fn mod_ready(&mut self, cx: &mut Context<Self>) -> bool {
        let s = self.shell.as_mut().unwrap();
        let m = &mut s.mods;
        assert!(m.error.is_empty() || m.step == 46, "{}", m.error);
        if m.busy {
            return false;
        }
        let target = std::env::var("NERI_MOD_VIEW").unwrap_or_default();
        const ID: &str = "org.neriplayer.native-demo";
        const TEST_TOKEN: &str = "fixture-private-access-7306";
        match m.step {
            0 => {
                if std::env::var_os("NERI_MOD_RESTART").is_some() {
                    m.selected = ID.into();
                    assert!(
                        m.service
                            .as_ref()
                            .unwrap()
                            .find(ID)
                            .unwrap()
                            .account_name
                            .is_some()
                    );
                    assert!(Secrets.read(ID).unwrap().unwrap().contains(TEST_TOKEN));
                    assert!(Secrets.read("org.neriplayer.other").unwrap().is_none());
                    m.step = 24;
                    self.act(Mod(Source(2)), cx);
                    return false;
                }
                m.step = 1;
                let port = std::env::var("NERI_TEST_PORT")
                    .unwrap()
                    .parse::<u16>()
                    .unwrap();
                m.inspect(
                    Origin::Bytes(
                        SAMPLE
                            .replace("MATCHCASES", &native::match_cases())
                            .replace(
                                "FORMTEST",
                                if target == "standalone" {
                                    "true"
                                } else {
                                    "false"
                                },
                            )
                            .replace(
                                "BLOCKTEST",
                                if target == "blocks" { "true" } else { "false" },
                            )
                            .replace(
                                "GALLERYTEST",
                                if target == "gallery" { "true" } else { "false" },
                            )
                            .replace("PORT", &port.to_string())
                            .replace(
                                "TLSNUM",
                                &std::env::var("NERI_WEB_PORT").unwrap_or("443".into()),
                            )
                            .into_bytes(),
                    ),
                    cx,
                )
            }
            1 => {
                let (_, v, g) = m.pending.as_mut().unwrap();
                assert_eq!(v.new_permissions.len(), 19);
                assert!(v.new_permissions.iter().any(|p| p == "ui.dialog"));
                assert!(g.is_empty());
                g.extend(v.new_permissions.iter().cloned());
                m.step = 2
            }
            2 => {
                if m.selected.is_empty() {
                    return false;
                }
                let v = m.service.as_ref().unwrap().find(&m.selected).unwrap();
                assert!(
                    v.running() && !v.contributions.pages.is_empty(),
                    "{}",
                    v.halt_message
                );
                let path = PathBuf::from(std::env::var_os("NERI_DRAG_TEST").unwrap())
                    .join("mods/index.json");
                let saved: Vec<InstalledMod> =
                    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
                assert!(saved.iter().any(|a| a.id() == v.id()
                    && a.grants == v.grants
                    && a.enabled
                    && a.sha256 == v.sha256));
                println!("PASS Wayland install, sandbox contributions and on-disk manifest/grants");
                m.step = 3;
                self.act(Mod(Toggle), cx)
            }
            3 => {
                assert!(
                    !m.service
                        .as_ref()
                        .unwrap()
                        .find(&m.selected)
                        .unwrap()
                        .enabled
                );
                m.step = 4;
                self.act(Mod(Toggle), cx)
            }
            4 => {
                assert!(
                    m.service
                        .as_ref()
                        .unwrap()
                        .find(&m.selected)
                        .unwrap()
                        .running()
                );
                println!("PASS sandbox disable and re-enable");
                if target == "embedded" {
                    let service = m.service.clone().unwrap();
                    m.step = 41;
                    m.work(
                        async move {
                            for (page, expected, case) in [
                                (7, "denied", "revoked ui.page"),
                                (4, "clean4", "onChange/update/run/show and named values"),
                                (5, "clean5", "Escape null"),
                                (6, "clean6", "page.back result"),
                                (10,"clean10","nested list retry page 2 and appended row callback"),
                            ] {
                                service.set_granted(ID, Permission::Page, page != 7);
                                let a = service
                                    .tapped(
                                        ID,
                                        "source.savedArtists",
                                        &neri_mod::json::json(&json!({"page":page})),
                                    )
                                    .await
                                    .map_err(|e| e.message)?;
                                if !a.get().contains(expected) {
                                    return Err(format!("embedded {case}"));
                                }
                                println!(
                                    "PASS embedded {case} {}",
                                    if page == 7 {
                                        "denied before load"
                                    } else {
                                        "cleanup once, closed and interval stopped"
                                    }
                                )
                            }
                            let revoke=async {
                                tokio::time::sleep(Duration::from_millis(850)).await;
                                service.set_granted(ID,Permission::Page,false);
                            };
                            let args=neri_mod::json::json(&json!({"page":8}));
                            let _=tokio::join!(service.tapped(ID,"source.savedArtists",&args),revoke);
                            tokio::time::sleep(Duration::from_millis(250)).await;
                            let a=service.tapped(ID,"source.savedArtists",&neri_mod::json::json(&json!({"page":9}))).await.map_err(|e|e.message)?;
                            if !a.get().contains("released"){return Err("missing cleanup after revoke".into())}
                            service.set_granted(ID,Permission::Page,true);
                            println!("PASS embedded live revoke closed view, cleanup once and stopped timer");
                            Ok(())
                        },
                        |_, _| {},
                        cx,
                    );
                    return false;
                }
                if target == "download" {
                    s.state.download_dir = Some(
                        PathBuf::from(std::env::var_os("NERI_DRAG_TEST").unwrap())
                            .join("downloads"),
                    );
                    let service = m.service.clone().unwrap();
                    m.step = 50;
                    m.work(
                        async move {
                            use neri_platform::api::mod_media;
                            let url=format!("http://127.0.0.1:{}/media/revoked",std::env::var("NERI_TEST_PORT").unwrap());
                            assert!(service.allows_url(ID,&url));
                            let marked=mod_media::mark_stream(&url,ID,&Default::default());
                            for perm in [Permission::LocalNetwork,Permission::Network,Permission::Source]{
                                service.set_granted(ID,perm,false);
                                assert!(matches!(mod_media::get(&marked,|r|r).await,Err(mod_media::MediaError::Refused(_))));
                                service.set_granted(ID,perm,true);
                            }
                            println!("PASS media gate rechecks LAN, network and source grants after resolution");
                            for page in [11, 12] {
                                for permission in [
                                    Permission::DownloadsRead,
                                    Permission::DownloadsWrite,
                                    Permission::PlatformRead,
                                    Permission::PlatformWrite,
                                ] {
                                    service.set_granted(ID, permission, page == 12);
                                }
                                let answer = service
                                    .tapped(
                                        ID,
                                        "source.savedArtists",
                                        &neri_mod::json::json(&json!({"page":page})),
                                    )
                                    .await
                                    .map_err(|e| format!("stage {page}: {}", e.message))?;
                                assert!(answer.get().contains("verified"));
                                if page == 11 {
                                    println!("PASS revoked platform/download read and write denied");
                                    println!("PASS songs.closest Vue oracle, invalid title and 200-candidate limit without platform grants")
                                }
                            }
                            Ok(())
                        },
                        |_, _| {},
                        cx,
                    );
                    self.act(Go(Page::Downloads), cx);
                    return false;
                }
                if target == "dialog" {
                    let service = m.service.clone().unwrap();
                    m.step = 40;
                    m.work(
                        async move {
                            for (page, expected) in [(1, "denied"), (2, "cancelled"),(3,"done")] {
                                service.set_granted(ID, Permission::Dialog, page != 1);
                                let answer = service
                                    .tapped(
                                        ID,
                                        "source.savedArtists",
                                        &neri_mod::json::json(&json!({"page":page})),
                                    )
                                    .await
                                    .map_err(|e| e.message)?;
                                if !answer.get().contains(expected) {
                                    return Err("unexpected sandbox answer".into());
                                }
                                if page == 1 {
                                    println!("PASS revoked ui.dialog denied by broker")
                                }else if page==2{
                                    println!("PASS Escape returned null and broker blocked immediate reprompt")
                                }
                            }
                            Ok(())
                        },
                        |_, _| {},
                        cx,
                    );
                    return false;
                }
                if matches!(target.as_str(), "login" | "qr") {
                    let service = m.service.as_ref().unwrap();
                    let page = service.web_login(ID).unwrap();
                    let other = reqwest::Url::parse("https://other.example.com/redirect").unwrap();
                    assert!(
                        page.may_open(&other)
                            && !page.cookie_addresses(&[other.clone()]).contains(&other)
                    );
                    service.set_granted(ID, Permission::LocalNetwork, false);
                    assert!(service.web_login(ID).is_none());
                    service.set_granted(ID, Permission::LocalNetwork, true);
                    println!(
                        "PASS ungranted redirect cookie scope excluded and LAN login blocked after revoke"
                    );
                    m.step = 30;
                    let tracks = s
                        .tracks
                        .iter()
                        .filter(|t| t.source == neri_model::TrackSource::Local)
                        .take(2)
                        .cloned()
                        .collect::<Vec<_>>();
                    assert_eq!(tracks.len(), 2);
                    self.play_set(tracks, 0, true, cx);
                    self.act(Mod(Scan), cx);
                    return false;
                }
                if target == "play" {
                    let service = m.service.as_ref().unwrap();
                    let url = format!(
                        "http://127.0.0.1:{}/signal.wav",
                        std::env::var("NERI_TEST_PORT").unwrap()
                    );
                    assert!(!service.allows_url(ID, "https://example.org/song"));
                    service.set_granted(ID, Permission::LocalNetwork, false);
                    assert!(!service.allows_url(ID, &url));
                    service.set_granted(ID, Permission::LocalNetwork, true);
                    assert!(service.allows_url(ID, &url));
                    service.set_granted(ID, Permission::PlayerControl, false);
                    println!("PASS undeclared host and revoked LAN permission rejected");
                    m.step = 20;
                    self.act(Mod(Login), cx);
                    let s = self.shell.as_mut().unwrap();
                    assert!(matches!(s.field.kind, Some(input::Kind::ModLogin(0))));
                    s.field.value = TEST_TOKEN.into();
                    self.act(super::Action::Submit, cx);
                    return false;
                }
                if target == "manage" {
                    return true;
                }
                if target == "standalone" {
                    m.step = 43;
                    self.act(Mod(Open(0)), cx);
                    return false;
                }
                if target == "blocks" || target == "gallery" {
                    m.step = 42;
                    self.act(Mod(Open(0)), cx);
                    return false;
                }
                m.step = 5;
                self.act(Mod(Open(0)), cx)
            }
            43 => {
                let v = m.stack.last().unwrap();
                if v.body["blocks"][0]["items"][2]["text"] != "已提交 · lake" {
                    return false;
                }
                assert_eq!(v.args["revision"], 2);
                if m.page_input().is_some() {
                    return false;
                }
                println!(
                    "PASS standalone Wayland nested tabs/switch, retained input on reorder, onChange, Enter submit and Escape blur"
                );
                gpui_renderer_wgpu::CAPTURE.store(true, std::sync::atomic::Ordering::Relaxed);
                m.step = 44;
            }
            44 => {
                if gpui_renderer_wgpu::FRAME.get().is_none() {
                    return false;
                }
                self.act(Mod(Back), cx);
                self.shell.as_mut().unwrap().mods.step = 45;
                self.act(Mod(Open(0)), cx)
            }
            45 => {
                assert_eq!(m.stack.last().unwrap().body["blocks"][0]["text"], "clean1");
                assert!(m.page_input().is_none());
                println!("PASS standalone Back closed one view, fresh reopen without stale focus");
                m.step = 46;
                m.service
                    .as_ref()
                    .unwrap()
                    .set_granted(ID, Permission::Page, false);
            }
            46 => {
                if !m.stack.is_empty() {
                    return false;
                }
                assert_eq!(m.error, "页面授权已失效");
                m.step = 47;
                self.act(Mod(Source(2)), cx)
            }
            47 => {
                assert_eq!(m.stack.last().unwrap().body["items"][0]["title"], "closed2");
                println!("PASS standalone live page permission revoke and cleanup exactly once");
                return true;
            }
            42 => {
                let v = m.stack.last().unwrap();
                if target == "gallery" {
                    let card = &v.body["blocks"][1];
                    if card["items"][0]["text"] != "已置顶" || !v.tree.animated() {
                        return false;
                    }
                    assert_eq!(card["style"]["padding"], 16);
                    assert_eq!(card["style"]["scale"], 1.04);
                    println!(
                        "PASS Wayland spring intermediate frame, retained padding, swipe start/end and menu callback"
                    );
                    return true;
                }
                if !v.tree.verified()
                    || v.body["blocks"][0]["items"][0]["items"][1]["items"][1]["text"]
                        != "已收藏 · 继续探索"
                {
                    return false;
                }
                println!(
                    "PASS nested grid/row update, custom vector, HTTP image and sandbox page.more 2/3 terminal"
                );
                return true;
            }
            41 => {
                assert!(m.question_id().is_none());
                return true;
            }
            50 => {
                if s.state.download_origins.is_empty() {
                    return false;
                }
                println!(
                    "PASS sandbox platform list, offers, match, signed-out rejection and download enqueue"
                );
                let service = m.service.clone().unwrap();
                m.step = 51;
                m.work(
                    async move {
                        let answer = service
                            .tapped(
                                ID,
                                "source.savedArtists",
                                &neri_mod::json::json(&json!({"page":13})),
                            )
                            .await
                            .map_err(|e| format!("stage 13: {}", e.message))?;
                        assert!(answer.get().contains("verified"));
                        Ok(())
                    },
                    |_, _| {},
                    cx,
                )
            }
            51 => {
                assert!(s.state.download_origins.is_empty());
                assert_eq!(
                    std::fs::read_dir(s.state.download_dir.as_ref().unwrap())
                        .unwrap()
                        .count(),
                    0
                );
                println!(
                    "PASS download.finished once, list/has, dedup, confirmed deletion and no temporary files"
                );
                return true;
            }
            40 => {
                assert!(m.question_id().is_none());
                println!(
                    "PASS sandbox dialog duplicate rejection, Escape null, sheet object answer"
                );
                println!(
                    "PASS Wayland text/switch/select/slider, ordered multi-choice, button payload"
                );
                println!("PASS progress update, cancellation callback and late update rejection");
                return true;
            }
            30 => {
                if m.auth.as_ref().unwrap().state != neri_mod::QrState::Expired {
                    return false;
                }
                println!("PASS QR expired and refreshed");
                m.step = 31;
                self.act(Mod(Scan), cx)
            }
            31 => {
                if m.auth.as_ref().unwrap().state != neri_mod::QrState::Scanned {
                    return false;
                }
                println!("PASS QR ticket, waiting and scanned");
                if target == "qr" {
                    return true;
                }
                m.step = 32
            }
            32 => {
                if m.auth.is_some() {
                    return false;
                }
                assert!(Secrets.read(ID).unwrap().unwrap().contains("qr-session"));
                assert_eq!(s.state.lists.last().unwrap().1.len(), 2);
                println!("PASS QR signed in and sandbox playlist create/reorder/remove/add");
                let service = m.service.clone().unwrap();
                m.step = 35;
                m.work(
                    async move {
                        service
                            .tapped(
                                ID,
                                "source.savedAlbums",
                                &neri_mod::json::json(&json!({"page":1})),
                            )
                            .await
                            .map_err(|e| e.message)
                    },
                    |_, _| {},
                    cx,
                )
            }
            35 => {
                assert!(!s.state.lists.iter().any(|(name, _)| name == "临时歌单"));
                println!("PASS Wayland confirmation and sandbox playlist deletion");
                m.step = 33;
                self.act(Mod(Logout), cx)
            }
            33 => {
                assert!(Secrets.read(ID).unwrap().is_none());
                m.step = 34;
                self.act(Mod(Web), cx)
            }
            34 => {
                assert!(Secrets.read(ID).unwrap().unwrap().contains(TEST_TOKEN));
                println!(
                    "PASS ephemeral WebKit TLS page, scoped HttpOnly cookie and sandbox web.finish"
                );
                return true;
            }
            20 => {
                assert!(
                    m.service
                        .as_ref()
                        .unwrap()
                        .find(ID)
                        .unwrap()
                        .account_name
                        .is_some()
                );
                m.step = 5;
                self.act(Mod(Open(0)), cx)
            }
            21 => {
                if s.resolving {
                    return false;
                }
                let a = self.audio.as_ref().unwrap();
                assert!(
                    a.queue.current_index == Some(2)
                        && a.queue.current().unwrap().source == neri_model::TrackSource::Mod,
                    "{}",
                    s.status
                );
                assert!(a.engine.is_playing);
                if a.engine.position_ms() < 500 {
                    return false;
                }
                assert!(
                    a.queue
                        .tracks
                        .iter()
                        .all(|t| t.url.starts_with("neri-mod://"))
                );
                println!(
                    "PASS sandbox source.url, player.current/queue, denied control, native PCM position={}ms",
                    a.engine.position_ms()
                );
                let service = m.service.clone().unwrap();
                service.set_granted(ID, Permission::PlayerControl, true);
                m.step = 22;
                m.work(
                    async move {
                        service
                            .call(
                                ID,
                                "source.playlists",
                                &neri_mod::json::json(&json!({"page":1})),
                                Duration::from_secs(5),
                                true,
                            )
                            .await
                            .map_err(|e| e.message)
                    },
                    |_, _| {},
                    cx,
                )
            }
            22 => {
                assert!(self.audio.as_ref().unwrap().engine.is_playing);
                m.service
                    .as_ref()
                    .unwrap()
                    .set_granted(ID, Permission::PlayerControl, false);
                println!(
                    "PASS authorized sandbox pause, state readback, resume and control revocation"
                );
                m.step = 60;
            }
            60..=65 => {
                let page = m.step;
                if page == 61 {
                    s.state.international = true;
                    s.state
                        .home_order
                        .insert("international".into(), vec!["feed".into()]);
                    s.state.home_hidden = vec!["feed".into()];
                }
                if page == 62 {
                    s.state.international = false;
                    s.state.home_order.remove("international");
                    s.state.home_hidden.clear();
                    let a = self.audio.as_ref().unwrap();
                    assert!(m.radio.is_some(), "radio stopped: {}", s.status);
                    if a.queue.tracks.len() != 5 || a.engine.position_ms() < 700 {
                        return false;
                    }
                    assert!(a.engine.is_playing);
                    println!("PASS radio PCM, dedup and append using recent songs");
                }
                let service = m.service.clone().unwrap();
                if page <= 62 {
                    for perm in [
                        Permission::Home,
                        Permission::AudioRead,
                        Permission::LibraryRead,
                        Permission::LibraryWrite,
                        Permission::HistoryRead,
                        Permission::PlayerControl,
                    ] {
                        service.set_granted(ID, perm, page != 60);
                    }
                }
                m.step += 1;
                m.work(
                    async move {
                        if page==64 || page==65 {
                            tokio::time::sleep(Duration::from_millis(450)).await;
                        }
                        let a = service
                            .tapped(
                                ID,
                                "source.savedArtists",
                                &neri_mod::json::json(&json!({"page":page})),
                            )
                            .await
                            .map_err(|e| e.message)?;
                        if !a.get().contains("ok") {
                            return Err("radio test".into());
                        }
                        if page == 62 {
                            service.set_granted(ID, Permission::AudioRead, false);
                            service.set_granted(ID, Permission::PlayerControl, false);
                            println!("PASS domestic/international homeSections, PCM bands, beat, waveform, live and paused state");
                        }
                        if page==64{
                            service.set_granted(ID,Permission::AudioRead,true);
                            println!("PASS audio.read revoked, no late callbacks");
                        }
                        println!("PASS sandbox radio/saved/history stage {page}");
                        Ok(())
                    },
                    |_, _| {},
                    cx,
                );
            }
            66 => {
                if m.service
                    .as_ref()
                    .unwrap()
                    .find(ID)
                    .unwrap()
                    .contributions
                    .live
                    .is_some()
                {
                    return false;
                }
                if !m.listeners.idle() {
                    return false;
                }
                println!("PASS audio regrant, listener removed, FFT and tap released");
                if m.radio.is_some() || s.resolving {
                    return false;
                }
                let path = PathBuf::from(std::env::var_os("NERI_DRAG_TEST").unwrap())
                    .join("drag-fixture.json");
                let state: State = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
                assert!(
                    state
                        .followed_creators
                        .iter()
                        .any(|f| f.key == "netease:artist:123456")
                );
                assert!(
                    serde_json::to_string(&state.journal)
                        .unwrap()
                        .contains("\"r1\"")
                );
                println!("PASS saved artist + history disk reload, stopped and revoked radio");
                return true;
            }
            24 => {
                assert_eq!(m.stack.last().unwrap().body["items"][0]["title"], "yes");
                println!(
                    "PASS fresh process sandbox session restored and second vault namespace isolated"
                );
                m.step = 25;
                self.act(Mod(Logout), cx)
            }
            25 => {
                assert!(Secrets.read(ID).unwrap().is_none());
                assert!(
                    m.service
                        .as_ref()
                        .unwrap()
                        .find(ID)
                        .unwrap()
                        .account_name
                        .is_none()
                );
                println!("PASS logout removed encrypted session");
                cx.quit();
                return false;
            }
            5 => {
                let v = m.stack.last().unwrap();
                assert!(
                    s.page == Page::ModPage && v.body["blocks"][0]["title"] == "沿途的风景",
                    "{}",
                    v.body
                );
                if v.body["blocks"][1]["text"] != "选择一张歌单，查看曲目。" {
                    return false;
                }
                assert!(v.args["revision"].as_u64().unwrap() >= 2);
                println!("PASS page.load, page.show and revision scoped page.update");
                if target == "page" {
                    return true;
                }
                m.step = 6;
            }
            6 => {
                if s.page == Page::ModPage {
                    return false;
                }
                assert!(
                    s.page == Page::ModCollection
                        && m.stack.last().unwrap().body["hasMore"] == true
                );
                m.step = 7;
                self.act(Mod(More), cx)
            }
            7 => {
                let v = m.stack.last().unwrap();
                assert_eq!(v.body["items"].as_array().unwrap().len(), 4);
                assert_eq!(v.body["items"][3]["id"], "day21");
                println!(
                    "PASS Wayland playlist click, source.playlist id, 2 pages and 4 distinct tracks"
                );
                if target == "play" {
                    m.step = 21;
                    self.act(Mod(PlaySong(2)), cx);
                    return false;
                }
                if target != "back" && target != "album" {
                    return true;
                }
                m.step = 8;
                self.act(Mod(Back), cx)
            }
            8 => {
                assert!(s.page == Page::ModPage && m.stack.len() == 1);
                println!("PASS collection back to original page");
                if target == "back" {
                    return true;
                }
                m.step = 9;
                self.act(Mod(Source(0)), cx)
            }
            9..=12 => {
                let (field, kind) = match m.step {
                    9 => ("items", "sections"),
                    10 => ("items", "artists"),
                    11 => ("tabs", "tabs"),
                    _ => ("items", "albums"),
                };
                let next = link(&m.stack.last().unwrap().body[field][0], kind).unwrap();
                m.step += 1;
                self.visit_mod(next, cx)
            }
            _ => {
                assert_eq!(m.stack.last().unwrap().body["items"][0]["id"], "sunrise");
                println!("PASS exploreMore, artist, artistItems tab and album detail");
                return true;
            }
        }
        false
    }
}
fn caption(text: impl Into<SharedString>) -> Div {
    div().text_sm().opacity(0.7).child(text.into())
}
fn section(title: &'static str) -> Div {
    div()
        .flex_none()
        .mt_2()
        .px_1()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(preferences::tr(title))
}
fn setting_row(icon: u8, title: &str, note: &str) -> Div {
    row()
        .flex_none()
        .min_w_0()
        .p_3()
        .rounded_xl()
        .bg(rgba(0x9999aa14))
        .child(
            row()
                .flex_none()
                .size(px(36.))
                .rounded_full()
                .justify_center()
                .bg(rgba(0x9888db22))
                .child(symbol(icon, 20.)),
        )
        .child(
            column()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_owned()),
                )
                .when(!note.is_empty(), |d| {
                    d.child(caption(note.to_owned()).line_clamp(2))
                }),
        )
}
fn byline(author: &str, version: &str) -> String {
    if author.is_empty() {
        version.to_owned()
    } else {
        format!("{author} · {version}")
    }
}
fn mod_row(i: usize, v: &InstalledMod, cx: &Context<Player>) -> Div {
    let info = &v.manifest;
    let note = if v.bundled && !info.description.is_empty() {
        info.description.clone()
    } else {
        byline(&info.author, &info.version)
    };
    let (label, tint) = if v.halt.is_some() {
        ("自动停用", 0xe16b7228)
    } else if v.running() {
        ("已启用", 0x38ad8528)
    } else if v.switched_on() {
        ("未运行", 0xeaa14528)
    } else {
        ("已停用", 0x9999aa20)
    };
    setting_row(52, &info.name, &note)
        .cursor_pointer()
        .hover(|d| d.bg(rgba(0x9999aa28)))
        .child(
            div()
                .flex_none()
                .rounded_full()
                .px_2()
                .py_1()
                .text_size(px(12.))
                .bg(rgba(tint))
                .child(label),
        )
        .child(symbol(41, 18.).opacity(0.6))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |p, _, _, cx| p.act(Mod(Detail(i)), cx)),
        )
}
fn appear(key: &'static str, body: Div) -> impl IntoElement {
    use gpui::AnimationExt;
    body.with_animation(
        key,
        gpui::Animation::new(Duration::from_millis(160)),
        |d, t| d.opacity(1. - 0.65 * (1. - t).powi(2)),
    )
}
impl Panel {
    fn status(&self, root: Div) -> Div {
        root.when(self.busy, |d| d.child(caption("加载中…")))
            .when(!self.error.is_empty(), |d| {
                d.child(div().text_color(rgb(0xe16b72)).child(self.error.clone()))
            })
    }
    pub(super) fn manage(&self, cx: &mut Context<Player>) -> Div {
        let key = if self.auth.is_some() {
            "mods-auth"
        } else if self.pending.is_some() {
            "mods-preview"
        } else if !self.selected.is_empty() {
            "mods-detail"
        } else {
            "mods-list"
        };
        column()
            .min_w_0()
            .flex_none()
            .child(appear(key, self.manage_body(cx)))
    }
    fn manage_body(&self, cx: &mut Context<Player>) -> Div {
        let mut root = self.status(column().min_w_0().flex_none().gap_2());
        if let Some(code) = &self.auth {
            return root.child(code.view(cx));
        }
        let Some(service) = &self.service else {
            return root.when(!self.busy && self.error.is_empty(), |d| {
                d.child(caption("正在准备模组列表…"))
            });
        };
        if let Some((_, preview, grants)) = &self.pending {
            let v = &preview.manifest;
            root = root
                .child(section("安装预览"))
                .child(
                    card()
                        .child(format!("{} · {}", v.name, v.version))
                        .child(caption(format!("{} · {}", v.author, v.id)))
                        .when_some(preview.installed_version.as_ref(), |d, old| {
                            d.child(format!("更新：{old} → {} · 保留原有授权", v.version))
                                .when(!preview.new_hosts.is_empty(), |d| {
                                    d.child(format!(
                                        "新增网络范围：{}",
                                        preview.new_hosts.join("、")
                                    ))
                                })
                        })
                        .when(!preview.skipped.is_empty(), |d| {
                            d.child(caption(format!("已跳过：{}", preview.skipped.join("、"))))
                        })
                        .when(!preview.files.is_empty(), |d| {
                            d.child(row().child(button(
                                format!("包内文件 · {}", preview.files.len()),
                                self.detail.files,
                                Mod(Manage(Command::Files)),
                                cx,
                            )))
                            .when(self.detail.files, |d| {
                                d.child(caption(preview.files.join("\n")))
                            })
                        })
                        .when(!v.description.is_empty(), |d| {
                            d.child(v.description.clone())
                        })
                        .child(caption(format!(
                            "网络范围：{}   ·   {} 字节",
                            if v.network_hosts.is_empty() {
                                "无".to_owned()
                            } else {
                                v.network_hosts.join("、")
                            },
                            preview.size_bytes
                        )))
                        .child(caption(format!("SHA-256   {}", preview.sha256))),
                )
                .child(section(if preview.new_permissions.is_empty() {
                    "新增权限"
                } else {
                    "新增权限 · 点击授权"
                }))
                .child(if preview.new_permissions.is_empty() {
                    caption("没有新增权限")
                } else {
                    row()
                        .flex_wrap()
                        .children(preview.new_permissions.iter().enumerate().map(|(i, key)| {
                            button(
                                manage::permission(key, &v.network_hosts),
                                grants.contains(key),
                                Mod(Grant(i)),
                                cx,
                            )
                        }))
                });
            let mut install = button(
                if preview.installed_version.is_some() {
                    "更新"
                } else {
                    "安装"
                },
                true,
                Mod(Install),
                cx,
            )
            .relative();
            if self.step == 2 {
                install = install
                    .child(
                        canvas(
                            |_, _, _| (),
                            |b: Bounds<Pixels>, _, _, _| {
                                println!(
                                    "DRAG_READY {} {}",
                                    f32::from(b.origin.x) + 20.,
                                    f32::from(b.origin.y) + 16.
                                )
                            },
                        )
                        .absolute()
                        .inset_0()
                        .size_full(),
                    )
                    .on_mouse_move(|_, _, _| println!("DRAG_HOVER"));
            }
            return root.child(
                row()
                    .child(install)
                    .child(button("取消", false, Mod(Cancel), cx)),
            );
        }
        if let Some(v) = service.find(&self.selected) {
            let info = &v.manifest;
            let mut hosts = info.network_hosts.clone();
            for host in &v.server_hosts {
                if !hosts.contains(host) {
                    hosts.push(host.clone())
                }
            }
            root = root
                .child(row().child(button("返回模组列表", false, Mod(Cancel), cx)))
                .child(
                    setting_row(52, &info.name, &byline(&info.author, &info.version)).child(
                        settings::toggle(
                            format!("mod-{}", info.id),
                            v.switched_on(),
                            Mod(Toggle),
                            cx,
                        ),
                    ),
                )
                .child(
                    card()
                        .child(caption(info.id.clone()))
                        .when(!info.description.is_empty(), |d| {
                            d.child(info.description.clone())
                        })
                        .when(!hosts.is_empty(), |d| {
                            d.child(caption(format!("网络范围：{}", hosts.join("、"))))
                        }),
                );
            if !v.halt_message.is_empty() {
                root = root.child(card().bg(rgba(0xe16b721c)).child(v.halt_message.clone()))
            }
            if info.kind == ModKind::Lx && v.switched_on() && !v.running() {
                root = root.child(caption("洛雪音源总开关已关闭，脚本暂未运行。"))
            }
            if v.running()
                && v.is_granted(Permission::Account)
                && let Some(login) = v
                    .contributions
                    .source
                    .as_ref()
                    .and_then(|src| src.login.as_ref())
            {
                root = root.child(section("账号"));
                if let Some(name) = &v.account_name {
                    root = root.child(
                        row()
                            .flex_wrap()
                            .child(name.clone())
                            .when_some(v.account_card.detail.as_ref(), |d, detail| {
                                d.child(caption(detail.clone()))
                            })
                            .when(v.account_expired, |d| {
                                d.child(caption("登录已过期，请重新登录"))
                            })
                            .child(button("退出账号", false, Mod(Logout), cx)),
                    )
                }
                if v.account_name.is_none() || v.account_expired {
                    root = root.child(
                        row()
                            .flex_wrap()
                            .when(login.form, |d| {
                                d.child(button("表单登录", true, Mod(Login), cx))
                            })
                            .when(login.qr, |d| {
                                d.child(button("扫码登录", true, Mod(Scan), cx))
                            })
                            .when_some(login.web.as_ref(), |d, w| {
                                d.child(button("网页登录", true, Mod(Web), cx))
                                    .child(caption(w.url.clone()))
                            })
                            .child(caption(login.hint.clone())),
                    )
                }
            }
            if v.running() && v.is_granted(Permission::Page) {
                if !v.contributions.pages.is_empty() {
                    root = root.child(section("模组页面"));
                }
                for (i, p) in v.contributions.pages.iter().enumerate() {
                    root = root.child(
                        row()
                            .flex_wrap()
                            .child(button(p.title.clone(), true, Mod(Open(i)), cx))
                            .child(caption(p.description.clone())),
                    )
                }
            }
            if v.running()
                && v.is_granted(Permission::Source)
                && let Some(src) = &v.contributions.source
            {
                root = root.child(
                    row().flex_wrap().child(src.name.clone()).children(
                        SOURCES
                            .iter()
                            .enumerate()
                            .filter(|(_, (key, _))| src.methods.iter().any(|k| k == key))
                            .map(|(i, (_, label))| button(*label, false, Mod(Source(i)), cx)),
                    ),
                )
            }
            root = self
                .own_settings(root, &v, cx)
                .child(section("权限"))
                .child(if info.permissions.is_empty() {
                    caption("此模组未申请权限")
                } else {
                    row()
                        .flex_wrap()
                        .children(info.permissions.iter().enumerate().map(|(i, k)| {
                            button(
                                manage::permission(k, &hosts),
                                v.grants.contains(k),
                                Mod(Grant(i)),
                                cx,
                            )
                        }))
                });
            return self.extras(root, &v, cx);
        }
        let list = self.installed();
        // Detail indexes the entire sorted list, including bundled entries.
        let hosted = list.iter().any(|v| v.id() == LX_HOST);
        let visible = list
            .iter()
            .enumerate()
            .filter(|(_, v)| !hosted || v.manifest.kind != ModKind::Lx);
        let installed = visible.clone().filter(|(_, v)| !v.bundled);
        let bundled = visible.filter(|(_, v)| v.bundled);
        root = root
            .child(section("已安装"))
            .when(installed.clone().next().is_none() && !self.busy, |d| {
                d.child(
                    caption(if list.is_empty() {
                        "还没有安装模组。可从文件或剪贴板添加。"
                    } else {
                        "还没有安装模组。可在下方添加，或查看应用自带的模组。"
                    })
                    .px_1(),
                )
            })
            .children(installed.map(|(i, v)| mod_row(i, v, cx)))
            .child(section("添加模组"))
            .child(
                setting_row(37, "从文件安装", "选择 ZIP 模组包或 .js 脚本，预览后安装。")
                    .child(button("选择文件", true, Mod(File), cx).flex_none()),
            )
            .child(
                setting_row(45, "从链接安装", "输入 HTTPS 模组包或脚本直链。")
                    .child(button("输入链接", false, Mod(Manage(Command::Link)), cx).flex_none()),
            )
            .child(
                setting_row(45, "粘贴代码", "读取剪贴板中的脚本，编辑后预览。")
                    .child(button("粘贴", false, Mod(Manage(Command::PasteCode)), cx).flex_none()),
            );
        if bundled.clone().next().is_some() {
            root = root
                .child(section("自带"))
                .children(bundled.map(|(i, v)| mod_row(i, v, cx)));
        }
        root.child(section("其他"))
            .child(
                setting_row(
                    39,
                    "排查模组问题",
                    "停用后可逐个重新启用，设置和数据会保留。",
                )
                .child(if list.iter().any(InstalledMod::switched_on) {
                    button("全部停用", false, Mod(DisableAll), cx).flex_none()
                } else {
                    caption("已全部停用")
                }),
            )
            .child(
                setting_row(45, "模组文档", "查看模组开发与使用说明。").child(button(
                    "打开文档",
                    false,
                    Mod(Manage(Command::Docs)),
                    cx,
                )),
            )
    }
}
