//! Export interpolated drawings without keeping an editable copy of every pose.
use super::{PlateRequest, ServeSession};
use crate::{
    film_export::{Effects, LightKey, Request, Stream},
    in_betweens::{self, Ease, Painter, Studio as _},
};
use serde::Deserialize;
use serde_json::Value;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Options {
    out: PathBuf,
    count: u32,
    #[serde(default)]
    ease: Ease,
    #[serde(default)]
    looped: bool,
    #[serde(default)]
    transparent: bool,
    #[serde(default)]
    light_keys: Vec<LightKey>,
    max_edge: Option<u32>,
    start_frame: Option<u32>,
}

impl ServeSession {
    pub(super) fn stream_keys(
        &self,
        count: u32,
        looped: bool,
        start_frame: Option<u32>,
    ) -> Result<(Vec<(String, u32)>, u32, u32), String> {
        if !(1..=in_betweens::MOST).contains(&count) {
            return Err("Use 1 to 60 intermediate frames per transition".into());
        }
        if !self.plates.camera().is_empty() {
            return Err("Use render_film for camera keys".into());
        }
        let mut keys = Vec::new();
        for strip in self.plates.strips() {
            if strip.active {
                keys = strip
                    .drawings
                    .into_iter()
                    .map(|(id, h)| (id.to_owned(), h))
                    .collect();
            } else if strip.drawings.len() > 1 {
                return Err("Other plates must be static for stream_film".into());
            }
        }
        if keys.len() < 2 {
            return Err("Select a glass plate with two or more key drawings".into());
        }
        let frames = keys.iter().map(|k| k.1 as u64).sum::<u64>()
            + (keys.len() - 1 + usize::from(looped)) as u64 * u64::from(count);
        if frames > 3600 {
            return Err("Stream at most 3600 frames".into());
        }
        let first = start_frame.unwrap_or(1);
        if !(1..=frames as u32).contains(&first) {
            return Err("Invalid start_frame".into());
        }
        Ok((keys, frames as u32, first))
    }
    pub(super) fn stream_film(&mut self, o: Options) -> Result<Value, String> {
        let (keys, frames, first) = self.stream_keys(o.count, o.looped, o.start_frame)?;
        let request = Request {
            out: o.out,
            repeat: None,
            max_edge: o.max_edge,
            effects: Effects {
                transparent: o.transparent,
                light_keys: o.light_keys,
            },
        };
        let mut writer = Stream::new(request, self.paint.dims, self.plates.fps(), frames, first)?;
        let restore = self.plates.stream_guard();
        let original = self.plates.frame() + 1;
        let result = (|| {
            let mut n = 0;
            let mut key_frame = 0;
            for (index, (id, hold)) in keys.iter().enumerate() {
                for _ in 0..*hold {
                    n += 1;
                    if n >= first {
                        if let Some(job) = &mut self.job {
                            job.check((n - first) as usize, (frames - first + 1) as usize)?;
                        }
                        self.write_pose(&mut writer, n, key_frame)?;
                    }
                }
                let after = key_frame + hold;
                if index + 1 == keys.len() && !o.looped {
                    break;
                }
                let req = in_betweens::Request {
                    from: Some(id.clone()),
                    to: Some(keys[(index + 1) % keys.len()].0.clone()),
                    count: o.count,
                    ease: o.ease,
                    hold: Some(1),
                };
                for step in 1..=o.count {
                    n += 1;
                    if n < first {
                        continue;
                    }
                    if let Some(job) = &mut self.job {
                        job.check((n - first) as usize, (frames - first + 1) as usize)?;
                    }
                    let plan = self.plates.plan_sample(&req, &self.recording, Some(step))?;
                    let mut painter = Painter::new(
                        plan,
                        self.plates.drawing_id(),
                        original,
                        self.plates.active_id(),
                    );
                    loop {
                        if let Some(done) = painter.step(self) {
                            done?;
                            break;
                        }
                        let _ = self.device.poll(wgpu::Maintain::Wait);
                    }
                    let scratch = painter.made.pop().ok_or("Missing temporary drawing")?;
                    drop(painter);
                    let frame = self.write_pose(&mut writer, n, after);
                    self.run(PlateRequest::DeleteDrawing { drawing: scratch })?;
                    self.plates.release_scratch();
                    frame?;
                    eprintln!("Streaming frame {n} of {frames}");
                }
                key_frame = after;
            }
            writer.finish()
        })();
        restore(&mut self.plates);
        self.run(PlateRequest::SelectFrame {
            frame: original,
            plate: None,
        })?;
        result
    }

    fn write_pose(&mut self, writer: &mut Stream, n: u32, frame: u32) -> Result<(), String> {
        let previous = self.plates.peek(Some(frame));
        let picture = self
            .plates
            .show_now(&self.device, &self.queue, &mut self.paint);
        let result = writer.frame(n, picture, &self.device, &self.queue);
        self.plates.peek(previous);
        result
    }
}
