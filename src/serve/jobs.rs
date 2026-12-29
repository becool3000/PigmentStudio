//! Cooperatively stop monitored requests at complete event or frame boundaries.
use super::{ServeRequest, ServeSession};
use serde_json::{json, Value};
use std::{io::Write, path::PathBuf, time::Instant};

pub(super) struct Job {
    dir: PathBuf,
    op: String,
    done: usize,
    total: usize,
    last: Instant,
}

impl Job {
    fn publish(&self, status: &str) -> Result<(), String> {
        let write = || -> std::io::Result<()> {
            let mut temp = tempfile::NamedTempFile::new_in(&self.dir)?;
            writeln!(
                temp,
                "{}",
                json!({"op":self.op,"status":status,"completed":self.done,"total":self.total,
                "unit":if self.op.ends_with("apply") || self.op=="load_recording" {"expanded_events"} else {"frames"}})
            )?;
            // Windows readers can briefly deny replacement while polling the file.
            // Skip a busy intermediate update instead of interrupting the drawing.
            let path = self.dir.join("progress.json");
            let mut delay = 2;
            loop {
                match temp.persist(&path) {
                    Ok(_) => return Ok(()),
                    Err(e) if matches!(e.error.raw_os_error(), Some(5 | 32 | 33)) => {
                        if status == "running" && delay > 8 {
                            return Ok(());
                        }
                        if delay > 128 {
                            return Err(e.error);
                        }
                        temp = e.file;
                        std::thread::sleep(std::time::Duration::from_millis(delay));
                        delay *= 2;
                    }
                    Err(e) => return Err(e.error),
                }
            }
        };
        write().map_err(|e| format!("Cannot write job progress: {e}"))
    }
    pub(super) fn check(&mut self, done: usize, total: usize) -> Result<(), String> {
        let initial = self.total == 0 || (self.done == 0 && done > 0);
        self.done = done;
        self.total = total;
        if done < total
            && self
                .dir
                .join("cancel")
                .try_exists()
                .map_err(|e| e.to_string())?
        {
            return Err(format!(
                "Cancelled {} after {done} of {total}. Check the saved progress before continuing.",
                self.op
            ));
        }
        if initial || self.last.elapsed().as_millis() >= 125 {
            self.publish("running")?;
            self.last = Instant::now();
        }
        Ok(())
    }
}

impl ServeSession {
    pub(super) fn run_job(&mut self, dir: PathBuf, request: Value) -> Result<Value, String> {
        let op = request["op"].as_str().unwrap_or_default().to_owned();
        if !matches!(
            op.as_str(),
            "apply" | "bulk_apply" | "load_recording" | "stream_film" | "render_film"
        ) {
            return Err(
                "run_job supports apply, bulk_apply, load_recording, stream_film and render_film."
                    .into(),
            );
        }
        let req: ServeRequest =
            serde_json::from_value(request).map_err(|e| format!("Invalid request JSON: {e}"))?;
        if self.applied_len != self.recording.events.len() {
            return Err("Complete or reload the recording first.".into());
        }
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::create_dir(&dir).map_err(|e| format!("Choose a new job directory: {e}"))?;
        let job = Job {
            dir,
            op,
            done: 0,
            total: 0,
            last: Instant::now(),
        };
        job.publish("starting")?;
        self.job = Some(job);
        let result = self.handle_inner(req);
        let mut job = self.job.take().unwrap();
        let status = match &result {
            Ok(_) => {
                job.done = job.total;
                "completed"
            }
            Err(e) if e.starts_with("Cancelled ") => "cancelled",
            Err(_) => "failed",
        };
        if let Err(e) = job.publish(status) {
            eprintln!("{e}");
        }
        result
    }
}
