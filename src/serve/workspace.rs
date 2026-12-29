//! Local study folders. Save immutable recordings and previews before moving a branch.
use super::*;
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    action: String,
    dir: Option<PathBuf>,
    name: Option<String>,
    from: Option<String>,
    out: Option<PathBuf>,
    #[serde(default)]
    names: Vec<String>,
    #[serde(default)]
    data: Value,
    #[serde(default)]
    notes: String,
    bounds: Option<[u32; 4]>,
    protection: Option<Mode>,
    expected_revision: Option<u64>,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Mode {
    Observe,
    #[default]
    Warn,
    Protect,
    Compare,
}
#[derive(Clone, Serialize, Deserialize)]
struct Region {
    bounds: [u32; 4],
    mode: Mode,
    notes: String,
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub(super) struct Book {
    #[serde(skip)]
    root: PathBuf,
    format: String,
    active: String,
    branches: BTreeMap<String, String>,
    snapshots: BTreeMap<String, String>,
    regions: BTreeMap<String, Region>,
    scene: BTreeMap<String, Value>,
    presets: BTreeMap<String, Value>,
    entries: Vec<Value>,
}

fn read<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T, String> {
    let f = fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?;
    serde_json::from_reader(std::io::BufReader::new(f)).map_err(|e| e.to_string())
}
fn write(path: &Path, object: &impl Serialize) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    {
        let mut buf = std::io::BufWriter::new(tmp.as_file_mut());
        serde_json::to_writer(&mut buf, object).map_err(|e| e.to_string())?;
        buf.flush().map_err(|e| e.to_string())?;
    }
    tmp.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}
fn key(name: &str) -> Result<&str, String> {
    if name.is_empty()
        || name.len() > 96
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return Err("Use 1–96 letters, digits, underscores or dashes for names".into());
    }
    Ok(name)
}
fn validate_bounds([x, y, w, h]: [u32; 4], d: CanvasDims) -> Result<(), String> {
    if w == 0 || h == 0 || x.saturating_add(w) > d.width || y.saturating_add(h) > d.height {
        return Err("Region outside the canvas".into());
    }
    Ok(())
}
fn overlap([x, y, w, h]: [u32; 4], [a, b, c, d]: [u32; 4]) -> bool {
    x < a.saturating_add(c)
        && y < b.saturating_add(d)
        && a < x.saturating_add(w)
        && b < y.saturating_add(h)
}
impl Book {
    fn save(&self) -> Result<(), String> {
        write(&self.root.join("journal.json"), self)
    }
    fn path(&self, name: &str, ext: &str) -> Result<PathBuf, String> {
        let id = self
            .snapshots
            .get(name)
            .ok_or_else(|| format!("Unknown checkpoint {name}"))?;
        Ok(self.root.join(key(id)?).join(format!("painting.{ext}")))
    }
    fn snapshot(&mut self, s: &mut ServeSession, name: &str, notes: &str) -> Result<(), String> {
        key(name)?;
        if self.snapshots.contains_key(name) {
            return Err(format!("Checkpoint {name} already exists"));
        }
        if s.plates.in_use()
            || s.plates.parked_recordings().next().is_some()
            || s.plates.can_restore()
            || s.applied_len != s.recording.events.len()
        {
            return Err("Named snapshots need a complete single easel. Export a .pigment project for glass or film.".into());
        }
        let dir = tempfile::Builder::new()
            .prefix("save-")
            .tempdir_in(&self.root)
            .map_err(|e| e.to_string())?;
        let mut recording = s.recording.clone();
        let resolve = |path: &mut String| -> Result<(), String> {
            let file = crate::recording::resolve_path(s.base_dir.as_deref(), path);
            *path = std::path::absolute(file)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .into_owned();
            Ok(())
        };
        if let Some(path) = &mut recording.underlayer_path {
            resolve(path)?
        }
        for event in &mut recording.events {
            match event {
                RecordedEvent::ImportUnderlayer { path } => resolve(path)?,
                RecordedEvent::ImportReference { .. } => {
                    return Err("A transient reference cannot be replayed".into())
                }
                _ => {}
            }
        }
        write(&dir.path().join("painting.json"), &recording)?;
        s.capture(
            &dir.path().join("painting.png"),
            CaptureSurface::Canvas,
            None,
            None,
            false,
            vision::View::Color,
            None,
        )?;
        let id = dir
            .keep()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        self.snapshots.insert(name.into(), id);
        self.entries.push(json!({"checkpoint":name,"branch":self.active,"events":recording.events.len(),"notes":notes,"revision":s.revision}));
        Ok(())
    }
    fn load(&self, s: &ServeSession, name: &str) -> Result<ServeSession, String> {
        let path = self.path(name, "json")?;
        let recording =
            Recording::parse(&crate::recording::read_text(&path).map_err(|e| e.to_string())?)?;
        for r in self.regions.values() {
            validate_bounds(r.bounds, recording.dims())?;
        }
        let mut paint = s.paint.sibling_at(recording.dims());
        paint.drop_coats();
        let mut restored = ServeSession::from_recording(
            s.device.clone(),
            s.queue.clone(),
            paint,
            recording,
            path.parent().map(Path::to_owned),
        )?;
        restored.adapter = s.adapter.clone();
        Ok(restored)
    }
    fn automatic(&mut self, s: &mut ServeSession) -> Result<String, String> {
        let mut i = self.snapshots.len();
        while self.snapshots.contains_key(&format!("auto-{i}")) {
            i += 1;
        }
        let name = format!("auto-{i}");
        self.snapshot(s, &name, "Before switching or restoring")?;
        self.branches.insert(self.active.clone(), name.clone());
        Ok(name)
    }
    fn events(data: &Value) -> Result<Vec<RecordedEvent>, String> {
        let req =
            serde_json::from_value::<ServeRequest>(json!({"op":"apply","events":data["events"]}))
                .map_err(|e| e.to_string())?;
        let ServeRequest::Apply { events } = req else {
            unreachable!()
        };
        if events.is_empty()
            || events.iter().any(|e| {
                !matches!(
                    e,
                    RecordedEvent::Stroke { .. }
                        | RecordedEvent::SetMix { .. }
                        | RecordedEvent::Service { .. }
                        | RecordedEvent::AutoFlow { .. }
                )
            })
        {
            return Err(
                "A technique needs brush events and cannot import or clear a surface".into(),
            );
        }
        Ok(events)
    }
    fn compare(&self, names: &[String], out: &Path) -> Result<Value, String> {
        let paths = names
            .iter()
            .map(|n| self.path(n, "png"))
            .collect::<Result<Vec<_>, _>>()?;
        let mut result = vision::sheet(&paths, out, 800)?;
        let mut reports = Vec::new();
        for file in paths {
            let (d, p) = vision::png(&file)?;
            let mut regions = BTreeMap::new();
            for (name, r) in &self.regions {
                validate_bounds(r.bounds, d)?;
                let [_, _, width, height] = r.bounds;
                regions.insert(
                    name,
                    vision::analyze(&vision::crop(&p, d, r.bounds), CanvasDims { width, height })
                        ["summary"]
                        .clone(),
                );
            }
            reports.push(json!({"summary":vision::analyze(&p,d)["summary"],"regions":regions}));
        }
        result["measurements"] = json!(reports);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ask(s: &mut ServeSession, request: Value) -> Result<Value, String> {
        let req = if request.get("action").is_some() {
            json!({"op":"workspace","request":request})
        } else {
            request
        };
        s.handle_inner(serde_json::from_value(req).unwrap())
    }
    #[test]
    fn dx12_workspace_branches_and_guards() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("study");
        let mut s = ServeSession::new().unwrap();
        ask(
            &mut s,
            json!({"op":"set_canvas_size","width":256,"height":160}),
        )
        .unwrap();
        ask(&mut s, json!({"action":"journal_start","dir":dir})).unwrap();
        let red = json!({"type":"gesture","kind":"sweep","recipe":[0,0,0,0,0,0,1,0],"path":[[25,51],[79,89],[148,82]],"diameter":20});
        let pass = json!({"op":"apply","events":[red]});
        ask(&mut s,json!({"action":"region_define","name":"keep","bounds":[56,55,40,43],"protection":"protect"})).unwrap();
        assert!(ask(&mut s, pass.clone()).is_err());
        assert!(s.recording.events.is_empty());
        ask(&mut s, json!({"action":"region_remove","name":"keep"})).unwrap();
        ask(&mut s, pass.clone()).unwrap();
        let pixel = json!({"op":"inspect_pixel","x":80,"y":74});
        let before = ask(&mut s, pixel.clone()).unwrap();
        assert!(before["wet_total"].as_f64().unwrap() > 0.);
        ask(&mut s, json!({"action":"checkpoint_create","name":"base"})).unwrap();
        ask(
            &mut s,
            json!({"action":"branch_create","name":"other","from":"base"}),
        )
        .unwrap();
        ask(&mut s, json!({"action":"branch_switch","name":"other"})).unwrap();
        ask(
            &mut s,
            json!({"op":"apply","events":[{"type":"dry_canvas"}]}),
        )
        .unwrap();
        ask(&mut s, json!({"action":"branch_switch","name":"main"})).unwrap();
        assert_eq!(ask(&mut s, pixel.clone()).unwrap(), before);
        ask(
            &mut s,
            json!({"action":"study_variant","name":"test","data":pass}),
        )
        .unwrap();
        ask(
            &mut s,
            json!({"action":"study_render","name":"test","from":"base"}),
        )
        .unwrap();
        assert_eq!(ask(&mut s, pixel.clone()).unwrap(), before);
        ask(&mut s,json!({"action":"study_compare","names":["base","test"],"out":tmp.path().join("compare.png")})).unwrap();
        drop(s);
        let mut s = ServeSession::new().unwrap();
        ask(&mut s, json!({"action":"journal_resume","dir":dir})).unwrap();
        assert_eq!(ask(&mut s, pixel).unwrap(), before);
    }
}

impl ServeSession {
    pub(super) fn guard_regions(&self, events: &[RecordedEvent]) -> Result<Vec<Value>, String> {
        let Some(book) = &self.book else {
            return Ok(vec![]);
        };
        if book.regions.is_empty() || events.is_empty() {
            return Ok(vec![]);
        }
        let mut hits = Vec::new();
        let mut tile = self.tile_state;
        let mut touches_all = false;
        let mut touched = HashSet::new();
        let mut cmds = vec![];
        let mut scan = |cmds: &mut Vec<Command>, _: bool| {
            for cmd in cmds.drain(..) {
                if let Command::Dab(dab) = cmd {
                    for (name, r) in &book.regions {
                        if overlap(dab.bounds(), r.bounds) {
                            touched.insert(name);
                        }
                    }
                }
            }
        };
        for e in events {
            if let RecordedEvent::Stroke {
                surface: SurfaceKind::Canvas,
                tile: wrap,
                ink,
                charcoal,
                ..
            } = e
            {
                if *ink || *charcoal || wrap.unwrap_or(tile) {
                    touches_all = true;
                    continue;
                }
            }
            if matches!(
                e,
                RecordedEvent::Lettering { .. }
                    | RecordedEvent::Stroke {
                        surface: SurfaceKind::Canvas,
                        ..
                    }
            ) {
                compile_into(
                    std::slice::from_ref(e),
                    &mut tile,
                    self.base_dir.as_deref(),
                    self.paint.dims,
                    &mut cmds,
                    &mut scan,
                )?;
                scan(&mut cmds, tile);
            } else if !matches!(
                e,
                RecordedEvent::SetMix { .. }
                    | RecordedEvent::AutoFlow { .. }
                    | RecordedEvent::Service { .. }
                    | RecordedEvent::Stroke {
                        surface: SurfaceKind::Palette,
                        ..
                    }
                    | RecordedEvent::SaveSwatch { .. }
                    | RecordedEvent::RemoveSwatch { .. }
                    | RecordedEvent::EquipRack { .. }
                    | RecordedEvent::Clear {
                        surface: SurfaceKind::Palette
                    }
            ) {
                touches_all = true;
            }
        }
        for (name, r) in &book.regions {
            if touches_all || touched.contains(name) {
                if r.mode == Mode::Protect {
                    return Err(format!(
                        "Pass intersects protected region {name}. Nothing applied."
                    ));
                }
                hits.push(json!({"region":name,"mode":r.mode,"notes":r.notes}));
            }
        }
        Ok(hits)
    }
    fn ensure_single(&self) -> Result<(), String> {
        if self.plates.in_use()
            || self.plates.parked_recordings().next().is_some()
            || self.plates.can_restore()
            || self.portrait.is_some()
        {
            return Err(
                "Workspace operations require a single easel outside the portrait workflow".into(),
            );
        }
        Ok(())
    }
    pub(super) fn workspace(&mut self, r: Request) -> Result<Value, String> {
        self.ensure_single()?;
        if let Some(n) = r.expected_revision {
            self.check_revision(n)?
        }
        let action = r.action.as_str();
        let name = r.name.as_deref().unwrap_or("");
        let out = || r.out.as_deref().ok_or("Specify out");
        let mut book = if matches!(action, "journal_start" | "journal_resume") {
            let dir = r.dir.ok_or("Specify dir")?;
            let mut b = if action == "journal_start" {
                fs::create_dir(&dir).map_err(|e| format!("Use a new journal folder: {e}"))?;
                Book {
                    format: "pigment-studio-workspace-v1".into(),
                    active: "main".into(),
                    ..Default::default()
                }
            } else {
                read::<Book>(&dir.join("journal.json"))?
            };
            if b.format != "pigment-studio-workspace-v1" {
                return Err("Unsupported journal".into());
            }
            b.root = dir;
            if b.regions.len() > 64 {
                return Err("Too many regions".into());
            }
            b
        } else {
            self.book
                .clone()
                .ok_or("Use journal_start or journal_resume first")?
        };
        let mut response = json!({});
        let mut replacement = None;
        match action {
            "journal_start" | "journal_note" => {
                book.entries.push(json!({"branch":book.active,"notes":r.notes,"data":r.data,"revision":self.revision}));
            }
            "journal_resume" => {
                let head = book.branches.get(&book.active);
                if let Some(target) = head {
                    if !self.recording.events.is_empty() || self.recording.underlayer_path.is_some()
                    {
                        return Err(
                            "Resume in a fresh session to preserve your current painting.".into(),
                        );
                    }
                    replacement = Some(book.load(self, target)?);
                } else {
                    for region in book.regions.values() {
                        validate_bounds(region.bounds, self.paint.dims)?;
                    }
                }
                response = json!({"active":book.active,"head":head,"scene":book.scene,"last":book.entries.last()});
            }
            "journal_review" | "checkpoint_list" | "branch_list" => return Ok(json!(book)),
            "journal_export" => {
                let path = out()?;
                if path.extension().is_some_and(|s| s == "html") {
                    use base64::{engine::general_purpose::STANDARD, Engine};
                    let mut html=String::from("<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width,initial-scale=1'><title>Painting journal</title><style>body{max-width:900px;margin:4vw auto;padding:0 3vw;background:#131d26;color:#eee;font:17px/1.5 system-ui}img{width:100%;margin-top:2em}h1,h2{font:normal 2em Georgia;color:#f6c598}small{color:#b8d4d9}p{white-space:pre-wrap;overflow-wrap:anywhere}</style><small>PIGMENT STUDIO</small><h1>Painting journal</h1>");
                    for item in &book.entries {
                        if let Some(n) = item["checkpoint"].as_str() {
                            let bytes =
                                fs::read(book.path(n, "png")?).map_err(|e| e.to_string())?;
                            html.push_str(&format!(
                                "<img alt='{}' src='data:image/png;base64,{}'>",
                                key(n)?,
                                STANDARD.encode(bytes)
                            ));
                        }
                        let escape = |key: &str| {
                            item[key]
                                .as_str()
                                .unwrap_or("")
                                .replace('&', "&amp;")
                                .replace('<', "&lt;")
                        };
                        if item["checkpoint"].is_string() {
                            html.push_str(&format!(
                                "<h2>{}</h2>",
                                escape("checkpoint").replace('-', " ")
                            ));
                        }
                        html.push_str(&format!(
                            "<small>{}</small><p>{}</p>",
                            escape("branch"),
                            escape("notes")
                        ));
                    }
                    fs::write(path, html).map_err(|e| e.to_string())?;
                } else {
                    write(path, &book)?
                }
                return Ok(json!({"out":path}));
            }
            "checkpoint_create" | "journal_checkpoint" | "study_create" => {
                book.snapshot(self, name, &r.notes)?;
                book.branches.insert(book.active.clone(), name.into());
                response =
                    json!({"recording":book.path(name,"json")?,"preview":book.path(name,"png")?});
            }
            "checkpoint_restore" | "branch_switch" => {
                let target = if action == "branch_switch" {
                    if name == book.active {
                        return Err("Already on this branch".into());
                    }
                    book.branches.get(name).ok_or("Unknown branch")?.clone()
                } else {
                    name.to_string()
                };
                let next = book.load(self, &target)?;
                let previous = book.automatic(self)?;
                if action == "branch_switch" {
                    book.active = name.into();
                }
                book.branches.insert(book.active.clone(), target.clone());
                replacement = Some(next);
                response = json!({"previous":previous,"restored":target,"branch":book.active});
            }
            "branch_create" => {
                key(name)?;
                if book.branches.contains_key(name) || name == book.active {
                    return Err("Branch exists".into());
                }
                let head = if let Some(from) = r.from {
                    book.path(&from, "json")?;
                    from
                } else {
                    book.automatic(self)?
                };
                book.branches.insert(name.into(), head);
            }
            "branch_delete" => {
                if name == book.active {
                    return Err("Cannot remove the active branch".into());
                }
                book.branches.remove(name).ok_or("Unknown branch")?;
            }
            "branch_export" => {
                let head = if name == book.active {
                    book.automatic(self)?
                } else {
                    book.branches.get(name).ok_or("Unknown branch")?.clone()
                };
                let dst = out()?;
                if dst.exists() {
                    return Err("Choose a new output file".into());
                }
                let ext = dst
                    .extension()
                    .and_then(|v| v.to_str())
                    .ok_or("Export .json or .png")?;
                if !matches!(ext, "json" | "png") {
                    return Err("Export .json or .png".into());
                }
                fs::copy(book.path(&head, ext)?, dst).map_err(|e| e.to_string())?;
                response = json!({"out":dst});
            }
            "checkpoint_compare" | "study_compare" | "study_export" => {
                return book.compare(&r.names, out()?)
            }
            "region_define" => {
                key(name)?;
                let bounds = r.bounds.ok_or("Supply bounds [x,y,width,height]")?;
                validate_bounds(bounds, self.paint.dims)?;
                if book.regions.len() >= 64 && !book.regions.contains_key(name) {
                    return Err("Limit of 64 regions".into());
                }
                book.regions.insert(
                    name.into(),
                    Region {
                        bounds,
                        mode: r.protection.unwrap_or_default(),
                        notes: r.notes,
                    },
                );
            }
            "region_remove" => {
                book.regions.remove(name).ok_or("Unknown region")?;
            }
            "scene_set" | "landmark_set" => {
                book.scene.insert(key(name)?.into(), r.data);
            }
            "preset_save" | "study_variant" => {
                key(name)?;
                Book::events(&r.data)?;
                book.presets.insert(name.into(), r.data);
            }
            "preset_load" => {
                return book
                    .presets
                    .get(name)
                    .cloned()
                    .ok_or("Unknown preset".into())
            }
            "preset_apply" => {
                let events = Book::events(book.presets.get(name).ok_or("Unknown preset")?)?;
                return self.handle_inner(ServeRequest::Apply { events });
            }
            "study_render" => {
                let mut test = book.load(
                    self,
                    r.from
                        .as_deref()
                        .ok_or("Specify the base checkpoint in from")?,
                )?;
                let events = Book::events(book.presets.get(name).ok_or("Unknown variant")?)?;
                test.apply_events(events)?;
                book.snapshot(&mut test, name, &r.notes)?;
                response = json!({"preview":book.path(name,"png")?});
            }
            _ => return Err("Unknown workspace action. See guide AGENT_TOOLS.md".into()),
        }
        book.save()?;
        if let Some(mut next) = replacement {
            next.recovery = self.recovery.take();
            next.revision = self.revision + 1;
            next.batch_receipts = std::mem::take(&mut self.batch_receipts);
            *self = next;
        }
        self.book = Some(book);
        response["revision"] = json!(self.revision);
        Ok(response)
    }
}
