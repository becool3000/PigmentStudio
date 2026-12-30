//! Resumable Windows production queue for independent recorded paintings.
mod resources;
mod worker;
use crate::recording::{self, RecordedEvent, Recording};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
    time::Instant,
};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;
use worker::{Stats, Worker};

const MIB: u64 = 1 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[serde(default, deserialize_with = "worker_count")]
    workers: usize,
    #[serde(default)]
    shared_recording: Option<PathBuf>,
    jobs: Vec<Job>,
}

fn worker_count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
    match serde_json::Value::deserialize(d)? {
        serde_json::Value::String(value) if value == "auto" => Ok(0),
        v => serde_json::from_value(v).map_err(serde::de::Error::custom),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    recording: Option<PathBuf>,
    underlayer: Option<PathBuf>,
    out: PathBuf,
    mode: Option<String>,
    bit_depth: Option<u32>,
    normal_convention: Option<String>,
    #[serde(default)]
    smooth_height: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Task {
    path: PathBuf,
    underlayer: Option<PathBuf>,
    tmp: PathBuf,
    mode: String,
    bit_depth: Option<u32>,
    normal_convention: Option<String>,
    smooth_height: bool,
}

fn digest(path: &Path) -> Result<String, String> {
    let mut hash = Sha256::new();
    io::copy(
        &mut File::open(path).map_err(|e| format!("{}: {e}", path.display()))?,
        &mut hash,
    )
    .map_err(err)?;
    Ok(format!("{:x}", hash.finalize()))
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Task {
    fn recording(&self) -> Result<Recording, String> {
        Recording::parse(&recording::read_text(&self.path).map_err(err)?)
    }

    fn fingerprint(&self) -> Result<(String, [u32; 2]), String> {
        let rec = self.recording()?;
        let dims = rec.dims();
        let mut hash = Sha256::new();
        hash.update(env!("CARGO_PKG_VERSION"));
        let mut settings = self.clone();
        settings.tmp.clear();
        hash.update(serde_json::to_vec(&settings).map_err(err)?);
        hash.update(digest(&self.path)?);
        let dir = self.path.parent().unwrap();
        let base = self
            .underlayer
            .clone()
            .or_else(|| rec.underlayer_path.as_ref().map(|p| dir.join(p)));
        for path in base
            .into_iter()
            .chain(rec.events.iter().filter_map(|event| match event {
                RecordedEvent::ImportUnderlayer { path } => Some(dir.join(path)),
                _ => None,
            }))
        {
            hash.update(digest(&path)?);
        }
        Ok((format!("{:x}", hash.finalize()), [dims.width, dims.height]))
    }
}

fn verify(path: &Path, dims: [u32; 2], bits: u32) -> Result<String, String> {
    let mut reader = png::Decoder::new(BufReader::new(File::open(path).map_err(err)?))
        .read_info()
        .map_err(err)?;
    let h = reader.info();
    if [h.width, h.height] != dims || h.bit_depth as u32 != bits {
        return Err("Unexpected PNG size or bit depth".into());
    }
    while reader.next_row().map_err(err)?.is_some() {}
    reader.finish().map_err(err)?;
    digest(path)
}

#[derive(Serialize, Deserialize)]
struct Receipt {
    input: String,
    output: String,
    stats: Stats,
}
#[derive(Default, Serialize, Deserialize)]
struct State {
    status: String,
    total: usize,
    completed: usize,
    workers: usize,
    free_ram_mb: Option<u64>,
    eta_seconds: Option<u64>,
    failed: BTreeMap<String, String>,
    receipts: BTreeMap<String, Receipt>,
}
impl State {
    fn save(&self, path: &Path) -> Result<(), String> {
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(err)?;
        serde_json::to_writer_pretty(tmp.as_file_mut(), self).map_err(err)?;
        tmp.as_file().sync_all().map_err(err)?;
        tmp.persist(path).map_err(err)?;
        Ok(())
    }
}
struct Pending {
    task: Task,
    out: PathBuf,
    key: String,
    input: String,
    dims: [u32; 2],
    bits: u32,
}
fn key(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

fn plan(root: &Path, m: Manifest, state: &mut State) -> Result<VecDeque<Pending>, String> {
    let mut seen = HashSet::new();
    let mut pending = VecDeque::new();
    for job in m.jobs {
        let mut out = root.join(&job.out);
        if !out
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            return Err("Production outputs must be .png".into());
        }
        let parent = out.parent().unwrap();
        fs::create_dir_all(parent).map_err(err)?;
        out = parent
            .canonicalize()
            .map_err(err)?
            .join(out.file_name().unwrap());
        let key = key(&out);
        if !seen.insert(key.clone()) {
            return Err(format!("Repeated output {}", out.display()));
        }
        let path = root
            .join(
                job.recording
                    .or_else(|| m.shared_recording.clone())
                    .ok_or("Missing recording")?,
            )
            .canonicalize()
            .map_err(err)?;
        let mode = job.mode.unwrap_or_else(|| "color".into());
        recording::parse_export_mode(&mode)?;
        let bits = recording::parse_bit_depth(job.bit_depth)? as u32;
        if !matches!(job.normal_convention.as_deref(), None | Some("gl" | "dx")) {
            return Err("Use gl or dx".into());
        }
        let task = Task {
            path,
            mode,
            underlayer: job.underlayer.map(|p| root.join(p)),
            tmp: PathBuf::new(),
            normal_convention: job.normal_convention,
            smooth_height: job.smooth_height,
            bit_depth: job.bit_depth,
        };
        let (input, dims) = task
            .fingerprint()
            .map_err(|e| format!("{}: {e}", task.path.display()))?;
        if out.try_exists().map_err(err)? {
            if let Some(old) = state.receipts.get(&key) {
                if old.input == input
                    && verify(&out, dims, bits).is_ok_and(|hash| hash == old.output)
                {
                    state.completed += 1;
                    continue;
                }
            }
            return Err(format!("{} already exists and does not match this job. Choose a new output or move the old file.",out.display()));
        }
        state.receipts.remove(&key);
        pending.push_back(Pending {
            task,
            out,
            key,
            input,
            dims,
            bits,
        });
    }
    state.receipts.retain(|k, _| seen.contains(k));
    Ok(pending)
}

fn render(
    slot: &mut Option<Worker>,
    mut job: Pending,
) -> Result<(tempfile::TempPath, Receipt), String> {
    let tmp = tempfile::Builder::new()
        .suffix(".png")
        .tempfile_in(job.out.parent().unwrap())
        .map_err(err)?
        .into_temp_path();
    job.task.tmp = tmp.to_path_buf();
    for attempt in 0..2 {
        if slot.is_none() {
            *slot = Some(Worker::start().map_err(err)?);
        }
        match slot.as_mut().unwrap().render(&job.task) {
            Ok(result) => {
                let stats = result?;
                let output = verify(&tmp, job.dims, job.bits)?;
                if job.task.fingerprint()?.0 != job.input {
                    return Err("Input changed during rendering".into());
                }
                return Ok((
                    tmp,
                    Receipt {
                        input: job.input,
                        output,
                        stats,
                    },
                ));
            }
            Err(e) => {
                *slot = None;
                if attempt == 1 {
                    return Err(format!("Worker failed twice: {e}"));
                }
            }
        }
    }
    unreachable!()
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

fn capacity(free: Option<u64>, active: usize, video: Option<(u64, u64)>, area: u64) -> usize {
    // Reserve 768 MiB for Windows. Include space for the canvas and temporary PNGs.
    let ram = free
        .map(|bytes| {
            let cost = (512 * MIB + area * 224).max(768 * MIB);
            let spare = bytes.saturating_sub(768 * MIB);
            if spare < 256 * MIB {
                0
            } else {
                active + (spare / cost) as usize
            }
        })
        .unwrap_or(1);
    let gpu = video
        .map(|(budget, used)| {
            let estimate = used.max(384 * MIB + area * 384);
            (budget.saturating_sub(512 * MIB) / estimate) as usize
        })
        .unwrap_or(1);
    ram.min(gpu.max(1))
}

fn run(path: &Path) -> Result<(), String> {
    let mut lock_options = File::options();
    lock_options.write(true).create(true).truncate(false);
    #[cfg(windows)]
    lock_options.share_mode(0);
    let _lock = lock_options
        .open(sidecar(path, ".lock"))
        .map_err(|e| format!("Cannot lock queue (already running?): {e}"))?;
    let file = sidecar(path, ".state.json");
    let pause = sidecar(path, ".pause");
    let m: Manifest =
        serde_json::from_reader(BufReader::new(File::open(path).map_err(err)?)).map_err(err)?;
    if m.jobs.is_empty() || m.workers > 8 {
        return Err("Supply jobs and workers 0 (auto) or 1 to 8".into());
    }
    let automatic = m.workers == 0;
    let limit = if automatic { 4 } else { m.workers };
    let mut state = State {
        total: m.jobs.len(),
        ..Default::default()
    };
    if file.try_exists().map_err(err)? {
        let old: State = serde_json::from_reader(BufReader::new(File::open(&file).map_err(err)?))
            .map_err(err)?;
        state.receipts = old.receipts;
    }
    let mut jobs = match plan(path.parent().unwrap(), m, &mut state) {
        Ok(jobs) => jobs,
        Err(e) => {
            state.status = "blocked".into();
            state.failed.insert("preflight".into(), e.clone());
            state.save(&file)?;
            return Err(e);
        }
    };
    let mut slots = Vec::new();
    let mut desired = 1usize;
    let mut best = None;
    let mut video = None;
    let mut seconds = 0.;
    let mut processed = 0;
    while !jobs.is_empty() {
        let foreground = resources::painting();
        let free = resources::free_ram();
        state.free_ram_mb = free.map(|n| n / MIB);
        let area = jobs
            .iter()
            .take(desired)
            .map(|j| u64::from(j.dims[0]) * u64::from(j.dims[1]))
            .max()
            .unwrap();
        let available = capacity(free, slots.len(), video, area);
        if pause.try_exists().map_err(err)? || foreground || available == 0 {
            slots.clear();
            let reason = if foreground {
                "artist_active"
            } else if available == 0 {
                "low_memory"
            } else {
                "paused"
            };
            if state.status != reason {
                state.workers = 0;
                state.status = reason.to_owned();
                state.eta_seconds = None;
                state.save(&file)?;
                eprintln!("Queue {reason} at {}/{}", state.completed, state.total);
            }
            if reason == "low_memory" {
                return Err(
                    "Insufficient free RAM. Run the same manifest again when memory is available."
                        .into(),
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(450));
            continue;
        }
        let count = desired.min(available).min(jobs.len());
        slots.resize_with(count, || None);
        state.workers = count;
        state.status = "running".into();
        state.save(&file)?;
        let start = Instant::now();
        let results = std::thread::scope(|scope| {
            let handles: Vec<_> = slots
                .iter_mut()
                .zip(jobs.drain(..count))
                .map(|(slot, job)| {
                    scope.spawn(move || {
                        let out = job.out.clone();
                        let k = job.key.clone();
                        (k, out, render(slot, job))
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        });
        let mut events = 0;
        let mut slowest = 0;
        let mut failure = false;
        for (k, out, result) in results {
            match result {
                Ok((temp, receipt)) => {
                    if let Some((budget, used)) = receipt.stats.video {
                        video = Some(video.map_or((budget, used), |(b, u): (u64, u64)| {
                            (b.min(budget), u.max(used))
                        }));
                    }
                    events += receipt.stats.events;
                    slowest = slowest.max(receipt.stats.elapsed_ms);
                    // Write the digest first. A crash on either side of publish is recoverable.
                    state.receipts.insert(k.clone(), receipt);
                    state.save(&file)?;
                    temp.persist_noclobber(&out).map_err(err)?;
                    state.completed += 1;
                }
                Err(e) => {
                    state.failed.insert(k, e);
                    failure = true;
                }
            }
        }
        seconds += start.elapsed().as_secs_f64();
        processed += count;
        state.eta_seconds = Some((seconds * jobs.len() as f64 / processed as f64).ceil() as u64);
        eprintln!(
            "{} / {} complete, {} failed, {} workers, ETA {}s",
            state.completed,
            state.total,
            state.failed.len(),
            count,
            state.eta_seconds.unwrap()
        );
        state.save(&file)?;
        // Only compare rendering time, not shader startup or file verification.
        let rate = events as f64 / slowest.max(1) as f64;
        if failure {
            desired = 1;
            slots.clear();
        } else if automatic && best.is_some_and(|(n, r)| count > n && rate < r * 1.05) {
            desired = best.unwrap().0;
        } else if !automatic || best.is_none_or(|(n, _)| count > n) {
            best = Some((count, rate));
            desired = (count + 1).min(limit);
        }
    }
    state.workers = 0;
    state.eta_seconds = Some(0);
    state.status = if state.failed.is_empty() {
        "complete"
    } else {
        "failed"
    }
    .into();
    state.save(&file)?;
    println!(
        "{}",
        serde_json::json!({"status":state.status,"completed":state.completed,"failed":state.failed,"state":file})
    );
    if !state.failed.is_empty() {
        return Err("Some assets failed. Check the state file.".into());
    }
    Ok(())
}

pub fn command(args: &[String]) -> Result<(), String> {
    if args[0] == "--production-worker" {
        return worker::serve();
    }
    let path = Path::new(args.get(1).ok_or("Expected manifest path")?)
        .canonicalize()
        .map_err(err)?;
    let flag = sidecar(&path, ".pause");
    match args[0].as_str() {
        "--production" => run(&path),
        "--production-pause" => File::create_new(flag).map(|_| ()).map_err(err),
        "--production-resume" => {
            if flag.try_exists().map_err(err)? {
                if flag.metadata().map_err(err)?.len() != 0 {
                    return Err("Unexpected pause marker".into());
                }
                fs::remove_file(flag).map_err(err)?;
            }
            Ok(())
        }
        "--production-status" => {
            println!(
                "{}",
                fs::read_to_string(sidecar(&path, ".state.json")).map_err(err)?
            );
            Ok(())
        }
        _ => Err("Unknown production command".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capacity_observes_ram_vram_and_missing_telemetry() {
        assert_eq!(capacity(None, 0, None, 0), 1);
        assert_eq!(capacity(Some(100 * MIB), 2, None, 0), 0);
        assert_eq!(
            capacity(Some(10240 * MIB), 1, Some((4096 * MIB, 1536 * MIB)), 0),
            2
        );
        assert_eq!(
            capacity(
                Some(10240 * MIB),
                1,
                Some((4096 * MIB, 1536 * MIB)),
                4096 * 4096
            ),
            1
        );
    }

    #[test]
    fn queue_validates_png_and_receipts_before_resume() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let file = dir.join("painting.json");
        fs::write(&file,r#"{"format":"pigment-studio-recording-v3","canvas_width":128,"canvas_height":128,"events":[]}"#).unwrap();
        let job = serde_json::json!({"recording":"painting.json","out":"one.png"});
        let manifest =
            |jobs| serde_json::from_value::<Manifest>(serde_json::json!({"jobs":jobs})).unwrap();
        let mut state = State::default();
        let mut items = plan(dir, manifest(vec![&job]), &mut state).unwrap();
        let task = items.pop_front().unwrap();
        let path = dir.join("one.png");
        assert!(plan(dir, manifest(vec![&job, &job]), &mut state).is_err());
        let mut enc = png::Encoder::new(File::create(&path).unwrap(), 128, 128);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header()
            .unwrap()
            .write_image_data(&vec![14; 128 * 128 * 4])
            .unwrap();
        assert!(plan(dir, manifest(vec![&job]), &mut state).is_err());
        let hash = verify(&path, [128, 128], 8).unwrap();
        assert!(verify(&path, [128, 129], 8).is_err());
        assert!(verify(&path, [128, 128], 16).is_err());
        state.receipts.insert(
            task.key,
            Receipt {
                input: task.input,
                output: hash,
                stats: Stats {
                    video: None,
                    allocated: None,
                    elapsed_ms: 0,
                    events: 0,
                },
            },
        );
        assert!(plan(dir, manifest(vec![&job]), &mut state)
            .unwrap()
            .is_empty());
        fs::write(&path, b"corrupt").unwrap();
        assert!(plan(dir, manifest(vec![&job]), &mut state).is_err());
        fs::remove_file(path).unwrap();
        assert_eq!(
            plan(dir, manifest(vec![&job]), &mut state).unwrap().len(),
            1
        );
    }
}
