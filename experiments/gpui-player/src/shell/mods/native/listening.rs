use super::*;
use neri_playback::analyzer::LiveAnalyzer;
use std::{collections::HashMap, time::Instant};

#[derive(Default)]
pub(in crate::shell::mods) struct Listeners {
    slots: HashMap<String, Slot>,
    analyzer: Option<LiveAnalyzer>,
}

struct Slot {
    listener: i64,
    next: Instant,
    pending: Option<tokio::task::JoinHandle<()>>,
}
impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(task) = self.pending.take() {
            task.abort()
        }
    }
}

fn active(m: &InstalledMod, foreground: bool) -> bool {
    m.running()
        && m.is_granted(Permission::AudioRead)
        && m.contributions
            .live
            .as_ref()
            .is_some_and(|v| foreground || v.background)
}

pub(super) fn state(panel: &Panel, id: &str, input: &Value, playing: bool) -> Value {
    let Some(m) = panel.service.as_ref().and_then(|s| s.find(id)) else {
        return json!({"live":false,"reason":"idle"});
    };
    let reason = if !m
        .contributions
        .live
        .as_ref()
        .is_some_and(|v| Some(v.listener) == input["listener"].as_i64())
    {
        "idle"
    } else if !active(&m, panel.foreground) {
        "background"
    } else if !playing {
        "paused"
    } else {
        return json!({"live":true});
    };
    json!({"live":false,"reason":reason})
}

pub(super) fn tick(p: &mut Player) {
    let Some(s) = p.shell.as_mut() else { return };
    let panel = &mut s.mods;
    let Some(service) = &panel.service else {
        return;
    };
    let listeners = &mut panel.listeners;
    let Some(a) = p.audio.as_ref() else {
        listeners.slots.clear();
        listeners.analyzer = None;
        return;
    };
    let shared = &a.engine.shared_audio_level;
    if listeners
        .analyzer
        .as_ref()
        .is_some_and(|tap| !tap.attached(shared))
    {
        listeners.slots.clear();
        listeners.analyzer = None;
    }
    let all = service.all();
    let allowed =
        |m: &InstalledMod| a.engine.is_playing && !s.resolving && active(m, panel.foreground);
    listeners.slots.retain(|id, slot| {
        all.iter().any(|m| {
            m.id() == id
                && allowed(m)
                && m.contributions
                    .live
                    .as_ref()
                    .is_some_and(|v| v.listener == slot.listener)
        })
    });
    let now = Instant::now();
    let mut frame = None;
    for m in all.iter().filter(|m| allowed(m)) {
        let spec = m.contributions.live.as_ref().unwrap();
        let slot = if let Some(slot) = listeners.slots.get_mut(m.id()) {
            slot
        } else {
            listeners.slots.entry(m.id().to_owned()).or_insert(Slot {
                listener: spec.listener,
                next: now,
                pending: None,
            })
        };
        if now < slot.next || slot.pending.as_ref().is_some_and(|t| !t.is_finished()) {
            continue;
        }
        if frame.is_none() {
            frame = listeners
                .analyzer
                .get_or_insert_with(|| LiveAnalyzer::new(shared))
                .pull();
        }
        let Some(f) = &frame else { break };
        let id = m.id().to_owned();
        let svc = service.clone();
        let listener = spec.listener;
        let data = neri_mod::json::json(&json!({
            "listener":listener,"positionMs":a.engine.position_ms(),"level":f.level,"beat":f.beat,
            "bands":f.bands(spec.bands.clamp(1,128) as usize),
            "waveform":f.waveform(spec.waveform.clamp(0,256) as usize)
        }));
        slot.next = now + Duration::from_secs_f64(1.0 / spec.fps.clamp(1, 30) as f64);
        slot.pending = Some(runtime().spawn(async move {
            if svc.find(&id).is_some_and(|m| {
                m.running()
                    && m.is_granted(Permission::AudioRead)
                    && m.contributions.live.is_some_and(|v| v.listener == listener)
            }) {
                let _ = svc
                    .call(&id, "audio.frame", &data, Duration::from_secs(3), false)
                    .await;
            }
        }));
    }
    if listeners.slots.is_empty() {
        listeners.analyzer = None;
    }
}

impl Listeners {
    pub(in crate::shell::mods) fn idle(&self) -> bool {
        self.slots.is_empty() && self.analyzer.is_none()
    }
}
