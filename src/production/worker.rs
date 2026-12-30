//! A persistent DX12 process per slot. Only the manager publishes a verified temp file.
use super::{resources, Task};
use crate::{gpu, recording};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdout, Command, Stdio},
    time::Instant,
};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[derive(Serialize, Deserialize, Debug)]
pub struct Stats {
    pub video: Option<(u64, u64)>,
    pub allocated: Option<u64>,
    pub elapsed_ms: u64,
    pub events: usize,
}

pub fn serve() -> Result<(), String> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::METAL,
        ..Default::default()
    });
    let (device, queue, adapter) = pollster::block_on(gpu::device(&instance, None))?;
    let info = adapter.get_info();
    let mut paint = gpu::PaintGpu::new(&device);
    let run = |task: Task, paint: &mut gpu::PaintGpu| -> Result<Stats, String> {
        let start = Instant::now();
        let rec = task.recording()?;
        let mode = recording::parse_export_mode(&task.mode)?;
        paint.export_bits = recording::parse_bit_depth(task.bit_depth)?;
        paint.smooth_height = task.smooth_height;
        paint.gl_normals = task.normal_convention.as_deref() == Some("gl");
        recording::render_modes_on_gpu(
            &device,
            &queue,
            paint,
            &rec,
            task.path.parent(),
            task.underlayer.as_deref(),
            &task.tmp,
            &[(task.mode.clone(), mode)],
        )?;
        Ok(Stats {
            video: resources::video(&info),
            allocated: device
                .generate_allocator_report()
                .map(|r| r.total_allocated_bytes),
            elapsed_ms: start.elapsed().as_millis() as u64,
            events: rec.events.len(),
        })
    };
    let mut stdout = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let task =
            serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let result = run(task, &mut paint);
        writeln!(stdout, "{}", serde_json::to_string(&result).unwrap())
            .and_then(|_| stdout.flush())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub struct Worker {
    child: Child,
    reader: BufReader<ChildStdout>,
}

impl Worker {
    pub fn start() -> std::io::Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command.arg("--production-worker");
        #[cfg(windows)]
        command.creation_flags(0x08000000 | 0x00004000); // no console, below normal priority
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let reader = BufReader::new(child.stdout.take().unwrap());
        Ok(Self { child, reader })
    }
    pub fn render(&mut self, task: &Task) -> std::io::Result<Result<Stats, String>> {
        let input = self.child.stdin.as_mut().unwrap();
        serde_json::to_writer(&mut *input, task)?;
        input.write_all(b"\n")?;
        input.flush()?;
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Err(std::io::Error::other(format!(
                "Worker exited ({})",
                self.child.wait()?
            )));
        }
        Ok(serde_json::from_str(&line)?)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.wait();
    }
}
