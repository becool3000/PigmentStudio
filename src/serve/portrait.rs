use super::*;
use crate::workflows::LAYERED;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufWriter, Write};

#[derive(Serialize, Deserialize)]
struct Stage {
    id: String,
    events: usize,
    frames: usize,
    notes: String,
}
#[derive(Serialize, Deserialize)]
struct Header {
    workflow: String,
    version: u32,
    width: u32,
    height: u32,
}
pub(super) struct Run {
    root: PathBuf,
    stages: Vec<Stage>,
    pending: Option<PathBuf>,
    frames: usize,
}
fn folder(root: &Path, i: usize) -> PathBuf {
    root.join(format!("{:02}-{}", i + 1, LAYERED.checkpoints[i].id))
}
fn write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let mut writer = BufWriter::new(fs::File::create(path).map_err(|e| e.to_string())?);
    serde_json::to_writer(&mut writer, value).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())
}
fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    serde_json::from_reader(std::io::BufReader::new(
        fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?,
    ))
    .map_err(|e| e.to_string())
}
fn safe_events(events: &[RecordedEvent]) -> Result<(), String> {
    if events.iter().any(|e| {
        matches!(
            e,
            RecordedEvent::ImportUnderlayer { .. } | RecordedEvent::ImportReference { .. }
        )
    }) {
        return Err("Inspect references separately. A portrait recording must start blank and contain no imports.".into());
    }
    Ok(())
}
impl ServeSession {
    pub(super) fn guard_portrait(&self, req: &ServeRequest) -> Result<(), String> {
        use ServeRequest::*;
        match req {
            OpenProject{..}|LoadRecording{..}|SetCanvasSize{..}|MoveStroke{..}|EditStroke{..}|DeleteStroke{..}|ReorderStroke{..}|ChangeStrokes{..}|UndoStrokes{..}|UndoBatch{..}|AddPlate{..}|SelectPlate{..}|ChangePlate{..}|DeletePlate{..}|RestorePlate{..}=>Err("Portrait sessions preserve checkpoint history. Append corrective strokes or resume a saved checkpoint in a fresh session.".into()),
            Apply{events}|BulkApply{events,..}|ApplyBatch{events,..}=>{
                if self.run()?.stages.len()==LAYERED.checkpoints.len(){return Err("All stages saved. Send workflow_finish.".into())}
                if self.applied_len!=self.recording.events.len(){return Err("Resume from the last complete stage.".into())}
                safe_events(events)?;
                if matches!(req,Apply{..}|BulkApply{..}){
                    if events.len()>MAX_BATCH_EVENTS{return Err("Use at most 64 events per portrait pass.".into())}
                    let mut tile=self.tile_state;
                    compile_events_dims(events,&mut tile,None,self.paint.dims)?;
                }
                Ok(())
            }
            _=>Ok(())
        }
    }
    fn run(&self) -> Result<&Run, String> {
        self.portrait
            .as_ref()
            .ok_or_else(|| "Use workflow_start or workflow_resume first.".into())
    }
    pub(super) fn portrait_status(&self) -> Result<Value, String> {
        let r = self.run()?;
        Ok(
            json!({"workflow":LAYERED.id,"version":1,"out":r.root,"completed":r.stages,"next":LAYERED.checkpoints.get(r.stages.len()),"events":self.applied_len,"revision":self.revision,"pending_frames":r.frames}),
        )
    }
    pub(super) fn start_portrait(
        &mut self,
        id: &str,
        out: PathBuf,
        resume: bool,
    ) -> Result<Value, String> {
        if id != LAYERED.id
            || self.portrait.is_some()
            || !self.recording.events.is_empty()
            || self.recording.underlayer_path.is_some()
        {
            return Err("Use layered-portrait in a fresh blank session.".into());
        }
        let dims = self.paint.dims;
        let header = if resume {
            read::<Header>(&out.join("workflow.json"))?
        } else {
            Header {
                workflow: id.into(),
                version: 1,
                width: dims.width,
                height: dims.height,
            }
        };
        let dims = CanvasDims::new(header.width, header.height);
        if header.workflow != id
            || header.version != 1
            || (dims.width, dims.height) != (header.width, header.height)
            || dims.project_bytes() > self.device.limits().max_buffer_size
        {
            return Err("Unsupported workflow version or canvas size for native readback.".into());
        }
        let mut stages = Vec::new();
        if resume {
            for i in 0..LAYERED.checkpoints.len() {
                let path = folder(&out, i);
                if !path.exists() {
                    break;
                }
                let stage: Stage = read(&path.join("stage.json"))?;
                if stage.id != LAYERED.checkpoints[i].id
                    || stage.frames == 0
                    || !path.join("painting.pigment").is_file()
                    || !path.join("preview.png").is_file()
                {
                    return Err(format!("Invalid checkpoint {}", path.display()));
                }
                stages.push(stage);
            }
            let mut rec = Recording {
                canvas_width: Some(dims.width),
                canvas_height: Some(dims.height),
                ..Default::default()
            };
            if let Some(last) = stages.last() {
                let path = folder(&out, stages.len() - 1).join("recording.json");
                rec = Recording::parse(
                    &crate::recording::read_text(&path).map_err(|e| e.to_string())?,
                )?;
                if rec.events.len() != last.events
                    || rec.underlayer_path.is_some()
                    || rec.canvas_width.unwrap_or(1024) != dims.width
                    || rec.canvas_height.unwrap_or(1024) != dims.height
                {
                    return Err("Checkpoint recording mismatch.".into());
                }
                safe_events(&rec.events)?;
            }
            self.recording = rec;
            self.reset_gpu_to_start()?;
            // Restore only the committed prefix, without retaining intermediate full-canvas snapshots.
            while self.applied_len < self.recording.events.len() {
                let end = (self.applied_len + STRIDE).min(self.recording.events.len());
                let chunk = &self.recording.events[self.applied_len..end];
                let cmds = compile_events_dims(chunk, &mut self.tile_state, None, self.paint.dims)?;
                self.paint.tile = self.tile_state;
                self.submit_commands(&cmds);
                self.applied_len = end;
            }
            self.revision += 1;
        } else {
            fs::create_dir(&out).map_err(|e| format!("Choose a new portrait folder: {e}"))?;
            write_json(&out.join("workflow.json"), &header)?;
        }
        self.portrait = Some(Run {
            root: out,
            stages,
            pending: None,
            frames: 0,
        });
        self.portrait_status()
    }
    pub(super) fn portrait_frame(&mut self) -> Result<Value, String> {
        let r = self.run()?;
        if r.stages.len() >= LAYERED.checkpoints.len()
            || self.applied_len != self.recording.events.len()
            || self.applied_len <= r.stages.last().map_or(0, |s| s.events)
        {
            return Err("Paint a pass in the current stage first.".into());
        }
        if r.pending.is_none() {
            let path = r.root.join(format!(
                ".pending-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            ));
            fs::create_dir(&path).map_err(|e| e.to_string())?;
            self.portrait.as_mut().unwrap().pending = Some(path);
        }
        let r = self.run()?;
        let path = r
            .pending
            .as_ref()
            .unwrap()
            .join(format!("frame-{:05}.png", r.frames));
        self.capture(
            &path,
            CaptureSurface::Canvas,
            None,
            Some(800),
            false,
            vision::View::Color,
            None,
        )?;
        self.portrait.as_mut().unwrap().frames += 1;
        Ok(json!({"frames":self.run()?.frames,"events":self.applied_len}))
    }
    pub(super) fn portrait_checkpoint(
        &mut self,
        id: String,
        notes: String,
    ) -> Result<Value, String> {
        let i = self.run()?.stages.len();
        if LAYERED.checkpoints.get(i).map(|s| s.id) != Some(id.as_str()) {
            return Err("Stage out of order. Read workflow_status.next.".into());
        }
        self.portrait_frame()?;
        let r = self.run()?;
        let temp = r.pending.clone().unwrap();
        let target = folder(&r.root, i);
        let stage = Stage {
            id,
            notes,
            frames: r.frames,
            events: self.applied_len,
        };
        self.capture(
            &temp.join("preview.png"),
            CaptureSurface::Canvas,
            None,
            None,
            false,
            vision::View::Color,
            None,
        )?;
        write_json(&temp.join("recording.json"), &self.recording)?;
        save_live_project(
            &self.device,
            &self.queue,
            &self.paint,
            &self.recording,
            &temp.join("painting.pigment"),
        )?;
        write_json(&temp.join("stage.json"), &stage)?;
        fs::rename(&temp, target).map_err(|e| e.to_string())?;
        let r = self.portrait.as_mut().unwrap();
        r.stages.push(stage);
        r.pending = None;
        r.frames = 0;
        self.portrait_status()
    }
    pub(super) fn finish_portrait(&self, mp4: bool) -> Result<Value, String> {
        let r = self.run()?;
        if r.stages.len() != LAYERED.checkpoints.len() {
            return Err("Complete all 12 checkpoints first.".into());
        }
        let d = self.paint.dims;
        let longest = d.width.max(d.height);
        let scale = |n: u32| {
            if longest <= 800 {
                n
            } else {
                (n * 800 + longest / 2) / longest
            }
        };
        let (w, h) = (scale(d.width), scale(d.height));
        let manifest = json!({"workflow":LAYERED.id,"version":1,"width":d.width,"height":d.height,"stages":r.stages,"recording":"recording.json","timelapse":"timelapse.gif"});
        write_json(&r.root.join("recording.json"), &self.recording)?;
        movie(r, w, h, mp4)?;
        write_json(&r.root.join("manifest.json"), &manifest)?;
        Ok(json!({"out":r.root,"manifest":manifest,"mp4":mp4}))
    }
}
fn movie(r: &Run, w: u32, h: u32, mp4: bool) -> Result<(), String> {
    let path = r.root.join("timelapse.gif");
    let tmp = r.root.join("timelapse.partial.gif");
    let mut out = BufWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
    let mut encoder =
        gif::Encoder::new(&mut out, w as u16, h as u16, &[]).map_err(|e| e.to_string())?;
    encoder
        .set_repeat(gif::Repeat::Infinite)
        .map_err(|e| e.to_string())?;
    for (i, stage) in r.stages.iter().enumerate() {
        for j in 0..stage.frames {
            let file = folder(&r.root, i).join(format!("frame-{j:05}.png"));
            let mut pixels = gpu::load_png_rgba_sized(&file, w, h)?;
            let mut frame = gif::Frame::from_rgba_speed(w as u16, h as u16, &mut pixels, 15);
            frame.delay = if j + 1 == stage.frames { 120 } else { 12 };
            encoder.write_frame(&frame).map_err(|e| e.to_string())?;
        }
    }
    encoder.into_inner().map_err(|e| e.to_string())?;
    out.flush().map_err(|e| e.to_string())?;
    drop(out);
    fs::rename(tmp, &path).map_err(|e| e.to_string())?;
    if mp4 {
        let mut command = std::process::Command::new(if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        });
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let status = command
            .args(["-nostdin", "-v", "error", "-y", "-ignore_loop", "1", "-i"])
            .arg(&path)
            .args([
                "-vf",
                "pad=ceil(iw/2)*2:ceil(ih/2)*2",
                "-r",
                "25",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
            ])
            .arg(r.root.join("timelapse.mp4"))
            .status()
            .map_err(|e| format!("MP4 requires FFmpeg on PATH: {e}"))?;
        if !status.success() {
            return Err(format!("FFmpeg failed: {status}"));
        }
    }
    Ok(())
}
