use super::*;

// A dialog can be opened while the outer sandbox call still owns Panel::busy.
// Its view, callback queue and lifetime are independent of the navigation stack.
pub(in crate::shell::mods::native) struct PageState {
    pub(super) tree: blocks::Tree,
    pub(super) service: Arc<Mods>,
    owner: String,
    pub(super) view: u64,
    pub(super) rev: u64,
    pub(super) blocks: Vec<Value>,
    pub(super) roots: usize,
    last: Vec<Value>,
    submit: Option<(u64, Value)>,
    pub(super) pending: Option<oneshot::Receiver<Result<Value, String>>>,
    pub(super) error: Option<String>,
    loading: bool,
    closed: bool,
    shown: std::cell::Cell<bool>,
}
fn close(service: &Mods, owner: &str, view: u64) {
    service.tell(
        owner,
        "page.close",
        &neri_mod::json::json(&json!({"view":view})),
    )
}
impl Drop for PageState {
    fn drop(&mut self) {
        self.finish()
    }
}
impl PageState {
    pub(super) fn visibility(&self, shown: bool) {
        if !self.closed && self.rev != 0 && self.shown.replace(shown) != shown {
            self.service.tell(
                &self.owner,
                "page.shown",
                &neri_mod::json::json(&json!({"view":self.view,"shown":shown})),
            )
        }
    }
    pub(in crate::shell::mods::native) fn finish(&mut self) {
        if !self.closed {
            self.closed = true;
            close(&self.service, &self.owner, self.view);
        }
    }
    fn dispatch(&mut self, mut args: Value) {
        let (tx, rx) = oneshot::channel();
        self.pending = Some(rx);
        let service = self.service.clone();
        let owner = self.owner.clone();
        let view = self.view;
        let loading = self.loading;
        args["view"] = json!(view);
        args["revision"] = json!(self.rev);
        runtime().spawn(async move {
            if tx.is_closed() {
                return;
            }
            let input = neri_mod::json::json(&args);
            let result = if loading {
                service
                    .call(&owner, "page.load", &input, Duration::from_secs(30), true)
                    .await
            } else {
                service.tapped(&owner, "page.run", &input).await
            }
            .map_err(|e| e.message)
            .and_then(|v| serde_json::from_str(v.get()).map_err(|e| e.to_string()));
            // Cancellation can race a not-yet-started page.load.
            if tx.send(result).is_err() && loading {
                close(&service, &owner, view)
            }
        });
    }
}

// Keep the original layout tree and index only its editable descendants.
fn collect(
    b: &mut Value,
    depth: u8,
    base: usize,
    out: &mut Vec<Value>,
    budget: &mut usize,
) -> Result<(), CallError> {
    if depth > 10 || *budget == 0 {
        return Err("弹窗布局过大".into());
    }
    *budget -= 1;
    if let Some(obj) = b.as_object_mut() {
        obj.remove("_nativeField");
    }
    let key = match b["type"].as_str() {
        Some("grid" | "view") => "items",
        Some("pager") => "pages",
        Some("input" | "search" | "slider" | "switch" | "select" | "tabs" | "chips")
            if depth > 0 =>
        {
            b["_nativeField"] = json!(base + out.len());
            out.push(b.clone());
            return Ok(());
        }
        _ if b["blocks"].is_array() => "blocks",
        _ => return Ok(()),
    };
    if let Some(children) = b.get_mut(key).and_then(Value::as_array_mut) {
        for child in children {
            collect(child, depth + 1, base, out, budget)?
        }
    }
    Ok(())
}
fn field(b: &Value) -> Result<Field, CallError> {
    let key = words(&b["id"], 128);
    let title = words(&b["title"], 128);
    let v = &b["value"];
    let control = match b["type"].as_str().unwrap_or("") {
        "button" => Control::Actions(vec![b.clone()]),
        "buttons" => Control::Actions(list(b, "items")?.iter().take(32).cloned().collect()),
        "input" | "search" => Control::Text(editor(&words(v, 4096))),
        "switch" => Control::Switch(v == true),
        "slider" => {
            let min = b["min"].as_f64().unwrap_or(0.);
            let max = b["max"].as_f64().unwrap_or(1.);
            if min >= max || !(max - min).is_finite() {
                return Err("滑块范围无效".into());
            }
            let step = b["step"].as_f64().unwrap_or(0.).max(0.);
            if step > 0. && !((max - min) / step).is_finite() {
                return Err("滑块步长无效".into());
            }
            Control::Slider {
                min,
                max,
                step,
                value: v.as_f64().unwrap_or(min).clamp(min, max),
            }
        }
        "select" | "tabs" | "chips" => {
            let multiple = b["type"] == "chips" && b["multiple"] == true;
            let options: Vec<_> = list(b, "options")?
                .iter()
                .filter_map(|o| {
                    let val = o.get("value").unwrap_or(o);
                    if !(val.is_string() || val.is_number() || val.is_boolean()) {
                        return None;
                    }
                    let title = o["title"]
                        .as_str()
                        .or(val.as_str())
                        .map(str::to_owned)
                        .unwrap_or_else(|| val.to_string());
                    Some(Row {
                        title,
                        detail: String::new(),
                        answer: val.clone(),
                        heading: false,
                        danger: false,
                    })
                })
                .collect();
            let max = if multiple { options.len() } else { 1 };
            let mut picked: BTreeSet<_> = options
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r.answer == *v || v.as_array().is_some_and(|a| a.contains(&r.answer))
                })
                .map(|(i, _)| i)
                .take(max)
                .collect();
            if b["type"] == "tabs" && picked.is_empty() && !options.is_empty() {
                picked.insert(0);
            }
            Control::Choice {
                options,
                multiple,
                min: 0,
                max,
                picked,
                select: true,
            }
        }
        "heading" | "title" => Control::Heading,
        _ => Control::Label(text(b, &["text", "title", "description"])),
    };
    Ok(Field {
        key,
        title,
        description: words(&b["detail"], 256),
        control,
    })
}
impl Form {
    pub(in crate::shell::mods) fn roots(&self) -> Value {
        let p = self.page.as_ref().unwrap();
        Value::Array(p.blocks[..p.roots].to_vec())
    }
    pub(in crate::shell::mods) fn standalone(
        service: Arc<Mods>,
        owner: String,
        view: u64,
        tree: blocks::Tree,
    ) -> Self {
        Self {
            opened: std::time::Instant::now(),
            page: Some(PageState::new(service, owner, view, tree, false)),
            title: String::new(),
            message: String::new(),
            confirm: String::new(),
            cancel: String::new(),
            sheet: false,
            items: vec![],
            buttons: vec![],
            fields: vec![],
            back: None,
            progress: None,
            active: None,
            search: None,
            result: None,
        }
    }
    pub(in crate::shell::mods) fn visible(&self, shown: bool) {
        if let Some(p) = &self.page {
            p.visibility(shown)
        }
    }
    pub(in crate::shell::mods::native) fn start_page(
        &mut self,
        service: Arc<Mods>,
        owner: String,
        id: u64,
        target: &Value,
    ) -> Result<(), CallError> {
        let name = target["page"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 256)
            .ok_or("无效弹窗页面")?;
        let mut p = PageState::new(service, owner, (1u64 << 40) + id, Default::default(), true);
        p.dispatch(json!({"page":name,"params":target.get("params").cloned().unwrap_or(json!({})),"shown":true}));
        self.page = Some(p);
        Ok(())
    }
}
impl PageState {
    fn new(
        service: Arc<Mods>,
        owner: String,
        view: u64,
        tree: blocks::Tree,
        loading: bool,
    ) -> Self {
        Self {
            tree,
            service,
            owner,
            view,
            rev: 0,
            blocks: vec![],
            roots: 0,
            last: vec![],
            submit: None,
            pending: None,
            error: None,
            loading,
            closed: false,
            shown: std::cell::Cell::new(true),
        }
    }
}
impl Form {
    pub(in crate::shell::mods::native) fn matches_view(&self, input: &Value) -> bool {
        self.page.as_ref().is_some_and(|p| input["view"] == p.view)
    }
    pub(in crate::shell::mods) fn refresh_page(
        &mut self,
        input: &Value,
        replace: bool,
    ) -> Result<(), CallError> {
        let p = self.page.as_mut().unwrap();
        let rev = input["revision"].as_u64().ok_or("页面版本错误")?;
        if if replace {
            rev <= p.rev
        } else {
            rev != p.rev || p.rev == 0
        } {
            return Ok(());
        }
        let incoming = input["blocks"].as_array().ok_or("页面内容无效")?;
        if incoming.len() > 500 {
            return Err("弹窗内容过多".into());
        }
        let mut blocks = if replace {
            incoming.clone()
        } else {
            let mut next = p.blocks[..p.roots].to_vec();
            for change in incoming {
                p.tree.update(&mut next, change);
            }
            next
        };
        let roots = blocks.len();
        let mut nested = vec![];
        let mut budget = 500;
        for root in &mut blocks {
            collect(root, 0, roots, &mut nested, &mut budget)?
        }
        blocks.extend(nested);
        if blocks
            .iter()
            .map(|b| b["options"].as_array().map_or(0, Vec::len))
            .sum::<usize>()
            > 500
        {
            return Err("弹窗选项过多".into());
        }
        let mut fields = blocks.iter().map(field).collect::<Result<Vec<_>, _>>()?;
        let mut last: Vec<_> = fields.iter().map(Field::value).collect();
        let old = p.blocks.len();
        let mut active = self
            .active
            .filter(|i| *i >= old)
            .map(|i| i - old + fields.len());
        let mut ids = BTreeSet::new();
        for f in &fields {
            if !f.key.is_empty() && !ids.insert(&f.key) {
                return Err("重复的内容块编号".into());
            }
        }
        for (i, b) in blocks.iter().enumerate() {
            let prior = if replace || b["id"].is_string() {
                p.blocks
                    .iter()
                    .position(|a| a["id"].is_string() && a["id"] == b["id"])
            } else {
                (i < p.blocks.len() && p.blocks[i]["id"].is_null()).then_some(i)
            };
            if let Some(j) = prior.filter(|&j| p.blocks[j]["type"] == b["type"]) {
                if self.active == Some(j) && b["enabled"] != false {
                    active = Some(i)
                }
                let supplied = if replace {
                    !b["value"].is_null()
                } else {
                    incoming.iter().any(|change| {
                        change["id"] == b["id"] && change["change"].get("value").is_some()
                    }) || p.blocks[j]["value"] != b["value"]
                };
                if !supplied
                    && ["min", "max", "step", "options", "multiple"]
                        .iter()
                        .all(|k| p.blocks[j][*k] == b[*k])
                    && matches!(
                        fields[i].control,
                        Control::Text(_)
                            | Control::Switch(_)
                            | Control::Slider { .. }
                            | Control::Choice { .. }
                    )
                {
                    std::mem::swap(&mut fields[i].control, &mut self.fields[j].control);
                    last[i] = p.last[j].clone()
                }
            }
        }
        self.active = active;
        self.fields.splice(..old, fields);
        p.last = last;
        p.blocks = blocks;
        p.roots = roots;
        if replace {
            p.submit = None
        }
        p.rev = rev;
        Ok(())
    }
    pub(super) fn page_edit(&mut self, edit: Edit) -> bool {
        let p = self.page.as_mut().unwrap();
        let i = match edit {
            Edit::Run(i, _)
            | Edit::Focus(i)
            | Edit::Slide(i, _)
            | Edit::Pick(i, _)
            | Edit::All(i) => i,
            Edit::Default if self.active.is_some() => self.active.unwrap(),
            _ => return false,
        };
        if i >= self.fields.len()
            && !(matches!(edit, Edit::Focus(_) | Edit::Default)
                && self.search.is_some()
                && i == self.fields.len())
        {
            return true;
        }
        let Some(b) = p.blocks.get(i) else {
            return false;
        };
        if b["enabled"] == false || p.closed {
            return true;
        }
        if let Edit::Run(_, j) = edit {
            if p.pending.is_none()
                && let Control::Actions(items) = &self.fields[i].control
                && let Some(item) = items.get(j).filter(|item| item["enabled"] != false)
                && let Some(run) = item["onClick"]["@"].as_u64()
            {
                p.dispatch(json!({"run":run}))
            }
            return true;
        }
        if matches!(edit, Edit::Default)
            && let Some(run) = b["onSubmit"]["@"].as_u64()
        {
            // Let outstanding onChange calls finish before Enter submits the value.
            p.submit = Some((run, self.fields[i].value()));
            return true;
        }
        if let Edit::Pick(_, j) = edit
            && b["type"] == "chips"
            && let Control::Choice { picked, .. } = &mut self.fields[i].control
            && picked.remove(&j)
        {
            return true;
        }
        false
    }
    pub(in crate::shell::mods) fn poll_page(&mut self) -> bool {
        let Some(p) = self.page.as_mut() else {
            return false;
        };
        if p.tree.poll() {
            return true;
        }
        if let Some(rx) = &mut p.pending {
            let result = match rx.try_recv() {
                Ok(v) => v,
                Err(oneshot::error::TryRecvError::Empty) => return false,
                Err(_) => Err("页面任务已结束".into()),
            };
            p.pending = None;
            let loading = std::mem::take(&mut p.loading);
            let error = match result {
                Ok(v) if loading => self.refresh_page(&v, true).err().map(|e| e.message),
                Ok(v) if v["gone"] == true => Some("页面操作已失效".into()),
                Ok(_) => None,
                Err(e) => Some(e),
            };
            let p = self.page.as_mut().unwrap();
            if error.is_some() {
                p.submit = None
            }
            p.error = error;
            return true;
        }
        for i in 0..p.blocks.len() {
            let val = self.fields[i].value();
            if val != p.last[i] {
                p.last[i] = val.clone();
                if let Some(run) = p.blocks[i]["onChange"]["@"].as_u64() {
                    p.dispatch(json!({"run":run,"value":val}));
                    return true;
                }
            }
        }
        if let Some((run, value)) = p.submit.take()
            && p.blocks
                .iter()
                .any(|b| b["enabled"] != false && b["onSubmit"]["@"] == run)
        {
            p.dispatch(json!({"run":run,"value":value}));
            return true;
        }
        false
    }
}
