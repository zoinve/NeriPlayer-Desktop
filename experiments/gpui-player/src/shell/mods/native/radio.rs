use super::*;

pub(in crate::shell) struct Station {
    owner: String,
    account: i64,
    seed: Value,
    method: &'static str,
    pending: Option<oneshot::Receiver<Result<Value, String>>>,
    opening: Option<(String, u64)>,
    playing: bool,
    last_len: usize,
}
fn account(m: &Panel, id: &str, seed: bool) -> Option<(i64, &'static str)> {
    let installed = m.service.as_ref()?.find(id)?;
    if !installed.running()
        || !installed.is_granted(Permission::Source)
        || !installed.is_granted(Permission::PlayerControl)
    {
        return None;
    }
    let src = installed.contributions.source?;
    if src.login.is_some() && installed.account_name.is_none() {
        return None;
    }
    let method = if src.methods.iter().any(|s| s == "radio") {
        "source.radio"
    } else if seed && src.methods.iter().any(|s| s == "similar") {
        "source.similar"
    } else {
        return None;
    };
    Some((installed.signed_in_at, method))
}
fn cancel(s: &mut Shell) {
    if let Some(st) = s.mods.radio.take()
        && st.opening.is_some_and(|(_, gen_id)| gen_id == s.generation)
        && s.resolving
    {
        s.cancel_open()
    }
}
pub(super) fn request(s: &mut Shell, r: &HostRequest) -> Result<Value, CallError> {
    if !s.mods.allowed(r, Permission::PlayerControl) {
        return Err(CallError::denied(Permission::PlayerControl));
    }
    let own = s.mods.radio.as_ref().filter(|x| x.owner == r.mod_id);
    match r.operation.as_str() {
        "player.radio" => {
            return Ok(json!(own.map_or("off", |x| if x.playing {
                "playing"
            } else {
                "starting"
            })));
        }
        "player.stopRadio" => {
            if own.is_some() {
                cancel(s)
            }
            return Ok(Value::Null);
        }
        _ => {}
    }
    if s.lan.active() {
        return Err("请先退出局域网房间".into());
    }
    let input: Value =
        serde_json::from_str(r.input.get()).map_err(|_| CallError::new("参数错误"))?;
    let seed = if input["song"].is_null() {
        Value::Null
    } else {
        let t = library_io::pick(s, &r.mod_id, &input["song"])?;
        if t.source != TrackSource::Mod {
            return Err("只能从自己的音源开始".into());
        }
        share(&t)
    };
    let (account, method) =
        account(&s.mods, &r.mod_id, !seed.is_null()).ok_or("请登录并启用电台音源")?;
    cancel(s);
    s.mods.radio = Some(Station {
        owner: r.mod_id.clone(),
        account,
        method,
        seed,
        pending: None,
        opening: None,
        playing: false,
        last_len: 0,
    });
    Ok(Value::Null)
}
pub(super) fn tick(p: &mut Player, cx: &mut Context<Player>) {
    let Some(s) = p.shell.as_mut() else { return };
    let Some(st) = s.mods.radio.as_ref() else {
        return;
    };
    if s.lan.active()
        || account(&s.mods, &st.owner, !st.seed.is_null()) != Some((st.account, st.method))
    {
        cancel(s);
        cx.notify();
        return;
    }
    if s.resolving {
        return;
    }
    let st = s.mods.radio.as_mut().unwrap();
    let queue = p.audio.as_ref().map(|a| &a.queue);
    if let Some((url, _)) = st.opening.take() {
        if queue.and_then(|q| q.current()).is_none_or(|t| t.url != url) {
            s.mods.radio = None;
            return;
        }
        st.playing = true;
    }
    let mut recent = vec![];
    if st.playing {
        let Some(q) = queue else {
            s.mods.radio = None;
            return;
        };
        if q.current()
            .and_then(|t| ModSongRef::from_track_id(&t.id))
            .is_none_or(|song| song.mod_id != st.owner)
        {
            s.mods.radio = None;
            return;
        }
        if st.pending.is_none() {
            if q.tracks.len() > q.current_index.unwrap_or(0) + 3 || q.tracks.len() == st.last_len {
                return;
            }
            st.last_len = q.tracks.len();
            recent = q
                .tracks
                .iter()
                .rev()
                .filter(|t| {
                    ModSongRef::from_track_id(&t.id).is_some_and(|song| song.mod_id == st.owner)
                })
                .take(20)
                .map(share)
                .collect();
            recent.reverse();
        }
    }
    if let Some(rx) = &mut st.pending {
        let result = match rx.try_recv() {
            Err(oneshot::error::TryRecvError::Empty) => return,
            Err(_) => Err("电台已关闭".to_string()),
            Ok(result) => result,
        };
        let mut station = s.mods.radio.take().unwrap();
        station.pending = None;
        let data = match result {
            Ok(v) => v,
            Err(e) => {
                s.status = e;
                return;
            }
        };
        let mut seen = HashSet::new();
        if station.playing
            && let Some(q) = queue
        {
            seen.extend(q.tracks.iter().map(|t| t.id.clone()))
        }
        let rows = data.as_array().or_else(|| data["items"].as_array());
        let tracks: Vec<_> = rows
            .into_iter()
            .flatten()
            .take(100)
            .filter_map(|x| {
                let mut x = x.clone();
                if x["id"].is_number() {
                    x["id"] = json!(x["id"].to_string())
                }
                library_io::pick(s, &station.owner, &x).ok()
            })
            .filter(|t| t.source == TrackSource::Mod && seen.insert(t.id.clone()))
            .collect();
        if tracks.is_empty() {
            s.status = "电台暂无更多歌曲".into();
            return;
        }
        if station.playing {
            p.audio.as_mut().unwrap().queue.enqueue_group(tracks, false);
            p.refresh();
            p.checkpoint(true);
        } else {
            let url = tracks[0].url.clone();
            p.play_set(tracks, 0, false, cx);
            station.opening = Some((url, p.shell.as_ref().unwrap().generation));
        }
        p.shell.as_mut().unwrap().mods.radio = Some(station);
        cx.notify();
        return;
    }
    let (tx, rx) = oneshot::channel();
    st.pending = Some(rx);
    let service = s.mods.service.clone().unwrap();
    let owner = st.owner.clone();
    let method = st.method;
    let query = if method == "source.radio" {
        json!({"song":st.seed,"recent":recent})
    } else {
        json!({"song":recent.last().unwrap_or(&st.seed)})
    };
    runtime().spawn(async move{
        let mut tx=tx;
        let args=neri_mod::json::json(&query);
        tokio::select!{
            _=tx.closed()=>{},
            answer=service.call(&owner,method,&args,Duration::from_secs(20),false)=>{
                let _=tx.send(answer.map_err(|e|e.message).and_then(|v|serde_json::from_str(v.get()).map_err(|_|"电台数据错误".into())));
            }
        }
    });
}
