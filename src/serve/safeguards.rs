//! Read-only checks for agents planning a film.
use super::{PlateRequest, ServeSession};
use crate::{
    film_export::{Effects, LightKey, Plan, Request, Stream},
    in_betweens::{self, Ease},
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preflight {
    out: Option<PathBuf>,
    format: Option<String>,
    frames: Option<u32>,
    fps: Option<u32>,
    repeat: Option<u32>,
    max_edge: Option<u32>,
    count: Option<u32>,
    start_frame: Option<u32>,
    #[serde(default)]
    looped: bool,
    #[serde(default)]
    ease: Option<Ease>,
    #[serde(default)]
    transparent: bool,
    #[serde(default)]
    light_keys: Vec<LightKey>,
}

impl ServeSession {
    pub(super) fn session_info(&mut self) -> Result<Value, String> {
        let film = self.run_plates(PlateRequest::List, None)?;
        let mut info = json!({"version":env!("CARGO_PKG_VERSION"),"gpu":self.adapter,"backend":"DX12",
            "canvas":{"width":self.paint.dims.width,"height":self.paint.dims.height,"tile":self.paint.tile},
            "revision":self.revision,"events":self.recording.events.len(),"active":film["active"],
            "frame":film["frame"],"frames":film["frames"],"fps":film["fps"],
            "drawing":film.get("drawing"),"drawing_memory":film["drawing_memory"],
            "operations":crate::agent_cli::SERVE_OPERATIONS,
            "film_formats":["png","gif","mp4"],"limits":{"apply_batch_events":super::MAX_BATCH_EVENTS,
            "apply_batch_samples":super::MAX_BATCH_SAMPLES,"max_fps":crate::plates::FASTEST,
            "brush_diameter_px":[1,512],"in_betweens":in_betweens::MOST},"journal_active":self.book.is_some(),"autosave":self.recovery_status()});
        if self.recovery.is_none() {
            match self.list_recovery(None) {
                Ok(files) => info["latest_recovery"] = files["snapshots"][0].clone(),
                Err(message) => info["recovery_error"] = json!(message),
            }
        }
        if let Some(w) = film.get("warnings") {
            info["warnings"] = w.clone();
        }
        Ok(info)
    }

    pub(super) fn preflight(&mut self, o: Preflight) -> Result<Value, String> {
        let film = self.run_plates(PlateRequest::List, None)?;
        let mut warnings = film
            .get("warnings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut report =
            json!({"ready":false,"drawing_memory":film["drawing_memory"],"revision":self.revision});
        let result = (|| -> Result<Value, String> {
            let fps = o.fps.unwrap_or(self.plates.fps());
            if !(1..=crate::plates::FASTEST).contains(&fps) {
                return Err("Use fps from 1 to 60.".into());
            }
            let check_path = o.out.is_some();
            let out = match (o.out, o.format.as_deref()) {
                (Some(p), _) => p,
                (None, Some("gif")) => "probe.gif".into(),
                (None, Some("mp4")) => "probe.mp4".into(),
                (None, Some("png")) => "frames".into(),
                _ => return Err("Supply out or format (png, gif, mp4).".into()),
            };
            let scratch = if !check_path {
                if o.start_frame.is_some() {
                    return Err("Resume checks require out.".into());
                }
                warnings.push(json!(
                    "No output path supplied. Disk and encoder checks use the temporary drive."
                ));
                Some(tempfile::tempdir().map_err(|e| e.to_string())?)
            } else {
                None
            };
            let out = scratch
                .as_ref()
                .map_or(out.clone(), |d| d.path().join(&out));
            let request = Request {
                out,
                repeat: o.repeat,
                max_edge: o.max_edge,
                effects: Effects {
                    transparent: o.transparent,
                    light_keys: o.light_keys,
                },
            };
            if o.transparent && film["back_to_front"][0]["visible"] == true {
                warnings.push(json!(
                    "The board is visible. Hide it for a transparent background."
                ));
            }
            if let Some(edge) = film["camera"].get("past_the_edge") {
                warnings.push(json!(format!(
                    "Camera stretches the board edge on frame {} by {} pixels.",
                    edge["frame"], edge["pixels"]
                )));
            }
            let dims = self.paint.dims;
            let actual = self.plates.frames();
            let first = o.start_frame.unwrap_or(1);
            let plan = if let Some(count) = o.count {
                if o.repeat.is_some() || o.frames.is_some() || o.fps.is_some() {
                    return Err("Streaming uses the key poses and current fps. Omit repeat, frames and fps.".into());
                }
                let (keys, n, _) = self.stream_keys(count, o.looped, o.start_frame)?;
                self.plates.check_drawing_capacity()?;
                let forecast = self.plates.estimate(dims, 1);
                if forecast["likely_to_fit"] == false {
                    warnings.push(json!("A full temporary drawing may exceed the budget."));
                }
                report["scratch_estimate"] = forecast;
                for i in 0..keys.len() - 1 + usize::from(o.looped) {
                    let req = in_betweens::Request {
                        from: Some(keys[i].0.clone()),
                        to: Some(keys[(i + 1) % keys.len()].0.clone()),
                        count,
                        ease: o.ease.unwrap_or_default(),
                        hold: Some(1),
                    };
                    self.plates.plan_sample(&req, &self.recording, Some(1))?;
                }
                Stream::validate(request, dims, fps, n, first)?
            } else {
                if o.start_frame.is_some() || o.looped || o.ease.is_some() {
                    return Err("Supply count to preflight a stream.".into());
                }
                let n = o.frames.unwrap_or(actual);
                if !(1..=360000).contains(&n) {
                    return Err("Choose 1 to 360000 timeline frames.".into());
                }
                if n != actual || fps != self.plates.fps() {
                    warnings.push(json!("Planned timing differs from the current film. Update the timeline and rerun before export."));
                    report["planning_only"] = json!(true);
                }
                Plan::new(request, dims, fps, n)?
            };
            let export = plan.probe(first)?;
            if export["available_disk_bytes"] == 0 {
                return Err("No free space on the output drive.".into());
            }
            if o.format.is_some_and(|f| export["encoder"] != f) {
                return Err("format and out disagree.".into());
            }
            if export["available_disk_bytes"].as_u64() < export["uncompressed_rgba_bytes"].as_u64()
            {
                warnings.push(json!(
                    "Uncompressed RGBA exceeds free disk space. Encoded size varies."
                ));
            }
            Ok(export)
        })();
        match result {
            Ok(export) => {
                report["ready"] = json!(report["planning_only"] != true);
                report["export"] = export;
            }
            Err(reason) => report["errors"] = json!([reason]),
        }
        report["warnings"] = warnings.into();
        Ok(report)
    }
}
