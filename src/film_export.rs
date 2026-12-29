//! Writing a film of glass plates as a looping GIF, an MP4 video or numbered images.
//!
//! Someone else draws the pictures one after another and sends them here, so a long film
//! never has to fit in memory. Nothing appears at the destination before it is complete.

#[cfg(windows)]
mod video;

use crate::{
    camera::Pose,
    gpu::{self, CanvasDims, PaintGpu},
    plates::{PerPlate, Plates},
};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
};

const MOST_REPEATS: u32 = 100;
/// Drawn pictures that wait for the writer.
const QUEUE: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Gif,
    Video,
    Images,
}

impl Kind {
    /// The name decides: `.gif`, `.mp4`, or a new folder for numbered images.
    fn of(out: &Path) -> Result<Self, String> {
        match out.extension().map(|end| end.to_ascii_lowercase()) {
            None => Ok(Self::Images),
            Some(end) if end == "gif" => Ok(Self::Gif),
            Some(end) if end == "mp4" => Ok(Self::Video),
            Some(_) => {
                Err("End out with .gif or .mp4, or name a new folder for numbered images.".into())
            }
        }
    }
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightKey {
    pub frame: u32,
    pub angle: f32,
    pub elevation: f32,
    #[serde(default)]
    pub tilt: [f32; 2],
}

#[derive(Clone, Debug, Default)]
pub struct Effects {
    pub transparent: bool,
    pub light_keys: Vec<LightKey>,
}
impl Effects {
    fn validate(&self, frames: u32, kind: Kind) -> Result<(), String> {
        if self.transparent && kind != Kind::Images {
            return Err("Transparent films require a numbered PNG folder".into());
        }
        let mut last = 0;
        for k in &self.light_keys {
            if k.frame <= last
                || k.frame > frames
                || !(0.0..=360.0).contains(&k.angle)
                || !(0.0..=90.0).contains(&k.elevation)
                || k.tilt.iter().any(|v| !(-60.0..=60.0).contains(v))
            {
                return Err("Light keys need increasing frame numbers from 1 through film length, angle 0 to 360, elevation 0 to 90 and two tilt angles within ±60 degrees".into());
            }
            last = k.frame;
        }
        Ok(())
    }
    fn at(&self, frame: u32) -> Option<LightKey> {
        let keys = &self.light_keys;
        let n = keys.partition_point(|k| k.frame < frame);
        let a = keys.get(n.saturating_sub(1))?;
        let b = keys.get(n).unwrap_or(a);
        let t = if a.frame == b.frame {
            0.
        } else {
            (frame - a.frame) as f32 / (b.frame - a.frame) as f32
        };
        let delta = (b.angle - a.angle + 180.).rem_euclid(360.) - 180.;
        Some(LightKey {
            frame,
            angle: (a.angle + t * delta).rem_euclid(360.),
            elevation: a.elevation + (b.elevation - a.elevation) * t,
            tilt: [0, 1].map(|i| a.tilt[i] + (b.tilt[i] - a.tilt[i]) * t),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    pub effects: Effects,
    pub out: PathBuf,
    /// How often a video plays the film.
    pub repeat: Option<u32>,
    pub max_edge: Option<u32>,
}

/// A checked request.
#[derive(Clone, Debug)]
pub struct Plan {
    effects: Effects,
    out: PathBuf,
    kind: Kind,
    canvas: CanvasDims,
    size: CanvasDims,
    fps: u32,
    /// The frames of the film.
    frames: u32,
    repeat: u32,
}

impl Plan {
    pub fn new(
        request: Request,
        canvas: CanvasDims,
        fps: u32,
        frames: u32,
    ) -> Result<Self, String> {
        Self::checked(request, canvas, fps, frames, false)
    }
    fn checked(
        request: Request,
        canvas: CanvasDims,
        fps: u32,
        frames: u32,
        resuming: bool,
    ) -> Result<Self, String> {
        let Request {
            effects,
            out,
            repeat,
            max_edge,
        } = request;
        let kind = Kind::of(&out)?;
        // A still can have its own light sweep without manufacturing a plate.
        let frames = if frames == 1 {
            let n = effects.light_keys.last().map_or(1, |k| k.frame);
            if n > 3600 {
                return Err("Use at most 3600 frames for a still light sweep".into());
            }
            n
        } else {
            frames
        };
        effects.validate(frames, kind)?;
        if frames < 2 {
            return Err(
                "The film has only one frame. Add a drawing first, or save a \
                        picture instead."
                    .into(),
            );
        }
        let repeat = repeat.unwrap_or(1);
        if !(1..=MOST_REPEATS).contains(&repeat) {
            return Err(format!("repeat has to be from 1 to {MOST_REPEATS}."));
        }
        if repeat > 1 && kind != Kind::Video {
            return Err("repeat is for .mp4. A GIF repeats forever.".into());
        }
        if max_edge == Some(0) {
            return Err("max_edge must be positive.".into());
        }
        if !resuming
            && kind == Kind::Images
            && std::fs::read_dir(&out).is_ok_and(|mut dir| dir.next().is_some())
        {
            return Err("The folder for the images already has something in it. \
                        Name a new one."
                .into());
        }
        let mut size = gpu::fit_within(canvas, max_edge);
        if kind == Kind::Video {
            // Video stores color for blocks of 2 × 2 pixels.
            size.width = (size.width & !1).max(2);
            size.height = (size.height & !1).max(2);
        }
        Ok(Self {
            effects,
            out,
            kind,
            canvas,
            size,
            fps,
            frames,
            repeat,
        })
    }

    pub(crate) fn probe(&self, first: u32) -> Result<Value, String> {
        if self.out.as_os_str().is_empty() || self.out.file_name().is_none() {
            return Err("Choose an output filename or new PNG folder.".into());
        }
        let path = std::path::absolute(&self.out).map_err(text)?;
        if path.try_exists().map_err(text)? && (self.kind != Kind::Images || !path.is_dir()) {
            return Err("Output already exists. Choose a fresh destination.".into());
        }
        let folder = path
            .ancestors()
            .find(|p| p.exists())
            .ok_or("Output drive is unavailable")?;
        if !folder.is_dir() {
            return Err("Output parent is not a directory".into());
        }
        // Exercise the destination and the real encoder without publishing a file.
        let scratch = tempfile::tempdir_in(folder).map_err(text)?;
        if self.kind == Kind::Video {
            #[cfg(windows)]
            drop(video::Video::new(self.size, self.fps, scratch.path())?);
            #[cfg(not(windows))]
            return Err("MP4 requires Windows".into());
        }
        let free = available_bytes(folder)?;
        let pending = self.total() - first + 1;
        let raw = u64::from(self.size.width) * u64::from(self.size.height) * 4 * u64::from(pending);
        Ok(
            json!({"frames":self.frames,"output_frames":self.total(),"frames_to_write":pending,
            "fps":self.fps,"width":self.size.width,"height":self.size.height,
            "available_disk_bytes":free,"uncompressed_rgba_bytes":raw,
            "encoder":match self.kind {Kind::Images=>"png",Kind::Gif=>"gif",Kind::Video=>"mp4"}}),
        )
    }

    /// All frames to write.
    fn total(&self) -> u32 {
        self.frames * self.repeat
    }
}

enum Picture {
    New(Receiver<Result<Vec<u8>, String>>),
    /// The one before stays for another frame.
    Same,
}

/// The writer at work. Dropping `pictures` early stops it without leaving anything behind.
struct Writer {
    pictures: SyncSender<Picture>,
    result: Receiver<Result<Value, String>>,
}

fn start(plan: Plan) -> Writer {
    let (pictures, queue) = mpsc::sync_channel(QUEUE);
    let (done, result) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(write(&plan, &queue));
    });
    Writer { pictures, result }
}

/// A film on its way to the writer, one picture for every step.
pub struct Filming {
    effects: Effects,
    pictures: Option<SyncSender<Picture>>,
    result: Receiver<Result<Value, String>>,
    frames: u32,
    total: u32,
    drawn: u32,
    /// Drawn, but the writer had no room.
    waiting: Option<Picture>,
    shown: (Vec<usize>, Option<Pose>),
}

impl Filming {
    pub fn start(plan: Plan) -> Self {
        let (frames, total) = (plan.frames, plan.total());
        let effects = plan.effects.clone();
        let Writer { pictures, result } = start(plan);
        Self {
            effects,
            pictures: Some(pictures),
            result,
            frames,
            total,
            drawn: 0,
            waiting: None,
            shown: Default::default(),
        }
    }

    /// The frames drawn so far and all of them.
    pub fn progress(&self) -> (u32, u32) {
        (self.drawn, self.total)
    }

    /// Draws at most one picture and never waits. Returns the result in the end. The plates
    /// keep showing the drawn frame, so call [`Plates::peek`] after that.
    ///
    /// The device has to be polled between the steps.
    pub fn step<E: PerPlate>(
        &mut self,
        plates: &mut Plates<E>,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        paint: &mut PaintGpu,
    ) -> Option<Result<Value, String>> {
        if self.waiting.is_none() && self.drawn < self.total {
            let frame = self.drawn % self.frames;
            let shown = plates.picture(frame, paint.dims);
            self.waiting = Some(
                if self.drawn > 0 && shown == self.shown && self.effects.light_keys.is_empty() {
                    Picture::Same
                } else {
                    plates.peek(Some(frame));
                    plates.look_through(true);
                    let mut encoder = device.create_command_encoder(&Default::default());
                    let picture = plates.show_now(device, queue, paint);
                    let key = self.effects.at(frame + 1);
                    let copy = picture.readback_film(
                        device,
                        queue,
                        &mut encoder,
                        self.effects.transparent,
                        key.map(|k| (k.angle, k.elevation, k.tilt)),
                    );
                    queue.submit([encoder.finish()]);
                    self.shown = shown;
                    Picture::New(PaintGpu::map_bytes_async(copy))
                },
            );
            self.drawn += 1;
        }
        if let Some((pictures, picture)) = self.pictures.as_ref().zip(self.waiting.take()) {
            match pictures.try_send(picture) {
                Err(TrySendError::Full(picture)) => self.waiting = Some(picture),
                Ok(()) if self.drawn < self.total => {}
                // All sent, or the writer failed and its result says why.
                _ => self.pictures = None,
            }
        }
        let result = match self.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("The film writer stopped.".into()),
        };
        plates.look_through(false);
        Some(result)
    }
}

trait Sink {
    fn add(&mut self, pixels: Vec<u8>) -> Result<(), String>;
    /// Keeps the last picture for one more frame.
    fn hold(&mut self) -> Result<(), String>;
    fn finish(self: Box<Self>, out: &Path) -> Result<(), String>;
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn write(plan: &Plan, queue: &Receiver<Picture>) -> Result<Value, String> {
    let folder = (plan.out.parent())
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder).map_err(text)?;
    let mut sink: Box<dyn Sink> = match plan.kind {
        Kind::Gif => Box::new(Gif::new(plan, folder)?),
        Kind::Images => Box::new(Images::new(plan, folder)?),
        #[cfg(windows)]
        Kind::Video => Box::new(video::Video::new(plan.size, plan.fps, folder)?),
        #[cfg(not(windows))]
        Kind::Video => return Err("Videos need Windows.".into()),
    };
    for _ in 0..plan.total() {
        match queue.recv().map_err(|_| "The film was stopped.")? {
            Picture::Same => sink.hold()?,
            Picture::New(pixels) => {
                let pixels = pixels.recv().map_err(text)??;
                let pixels = gpu::unpad_rgba(&pixels, plan.canvas);
                sink.add(if plan.size == plan.canvas {
                    pixels
                } else {
                    if plan.effects.transparent {
                        gpu::scale_alpha(&pixels, plan.canvas, plan.size)
                    } else {
                        gpu::downsample_rgba(&pixels, plan.canvas, plan.size)
                    }
                })?;
            }
        }
    }
    sink.finish(&plan.out)?;
    Ok(json!({
        "out": plan.out, "frames": plan.total(), "fps": plan.fps,
        "seconds": f64::from(plan.total()) / f64::from(plan.fps),
        "width": plan.size.width, "height": plan.size.height,
    }))
}

struct Images {
    size: CanvasDims,
    folder: tempfile::TempDir,
    count: u32,
}

impl Images {
    fn new(plan: &Plan, folder: &Path) -> Result<Self, String> {
        Ok(Self {
            size: plan.size,
            folder: tempfile::Builder::new()
                .prefix(".film-")
                .tempdir_in(folder)
                .map_err(text)?,
            count: 0,
        })
    }

    fn path(&self, number: u32) -> PathBuf {
        self.folder.path().join(format!("frame-{number:04}.png"))
    }
}

impl Sink for Images {
    fn add(&mut self, pixels: Vec<u8>) -> Result<(), String> {
        self.count += 1;
        gpu::write_png_sized(&self.path(self.count), &pixels, self.size, true)
    }

    fn hold(&mut self) -> Result<(), String> {
        self.count += 1;
        let (last, next) = (self.path(self.count - 1), self.path(self.count));
        std::fs::copy(last, next).map(drop).map_err(text)
    }

    fn finish(self: Box<Self>, out: &Path) -> Result<(), String> {
        if out.exists() {
            // Fails if something was put into it in the meantime.
            std::fs::remove_dir(out).map_err(text)?;
        }
        std::fs::rename(self.folder.path(), out).map_err(text)
    }
}

/// The colors of a GIF have to suit the whole film, or they would flicker. So the pictures
/// wait in a file until all have been seen.
struct Gif {
    size: CanvasDims,
    fps: u32,
    file: tempfile::NamedTempFile,
    waiting: BufWriter<File>,
    samples: Vec<u8>,
    /// The frames that each picture stays.
    holds: Vec<u32>,
}

const GIF_COLORS: usize = 255;
const CLEAR: u8 = 255;

impl Gif {
    fn new(plan: &Plan, folder: &Path) -> Result<Self, String> {
        if plan.size.width.max(plan.size.height) > u32::from(u16::MAX) {
            return Err("The picture is too large for a GIF.".into());
        }
        Ok(Self {
            size: plan.size,
            fps: plan.fps,
            file: tempfile::NamedTempFile::new_in(folder).map_err(text)?,
            waiting: BufWriter::new(tempfile::tempfile().map_err(text)?),
            samples: Vec::new(),
            holds: Vec::new(),
        })
    }
}

/// The pictures of a GIF that can be shown, and their time in hundredths of a second. A GIF
/// can't change faster than every two hundredths, so some pictures are left out.
fn gif_times(holds: &[u32], fps: u32) -> Vec<(usize, u16)> {
    let at = |frame: u32| (u64::from(frame) * 100 + u64::from(fps) / 2) / u64::from(fps);
    let mut frame = 0;
    let mut starts: Vec<(usize, u64)> = Vec::new();
    for (index, hold) in holds.iter().enumerate() {
        let start = at(frame);
        if starts.last().is_none_or(|(_, last)| start >= last + 2) {
            starts.push((index, start));
        }
        frame += hold;
    }
    let ends: Vec<_> = (starts.iter().skip(1))
        .map(|(_, start)| *start)
        .chain([at(frame)])
        .collect();
    (starts.into_iter().zip(ends))
        .map(|((index, start), end)| {
            let time = (end - start).clamp(2, u64::from(u16::MAX));
            (index, time as u16)
        })
        .collect()
}

impl Sink for Gif {
    fn add(&mut self, pixels: Vec<u8>) -> Result<(), String> {
        let stride = (pixels.len() / 4 / 4096).max(1);
        let shift = self.holds.len() % stride;
        for pixel in pixels.chunks_exact(4).skip(shift).step_by(stride) {
            self.samples.extend_from_slice(pixel);
        }
        self.holds.push(1);
        self.waiting.write_all(&pixels).map_err(text)
    }

    fn hold(&mut self) -> Result<(), String> {
        *self.holds.last_mut().ok_or("The film has no picture.")? += 1;
        Ok(())
    }

    fn finish(self: Box<Self>, out: &Path) -> Result<(), String> {
        let Self {
            size,
            fps,
            mut file,
            waiting,
            samples,
            holds,
        } = *self;
        let mut waiting = waiting.into_inner().map_err(text)?;
        waiting.rewind().map_err(text)?;
        let mut waiting = BufReader::new(waiting);
        let colors = color_quant::NeuQuant::new(5, GIF_COLORS, &samples);
        let (width, height) = (size.width as u16, size.height as u16);
        let writer = BufWriter::new(file.as_file_mut());
        let mut encoder =
            gif::Encoder::new(writer, width, height, &colors.color_map_rgb()).map_err(text)?;
        encoder.set_repeat(gif::Repeat::Infinite).map_err(text)?;

        let count = size.width as usize * size.height as usize;
        let mut times = gif_times(&holds, fps).into_iter().peekable();
        let mut pixels = vec![0; count * 4];
        let mut before = Vec::new();
        let mut shown = vec![CLEAR; count];
        for index in 0..holds.len() {
            waiting.read_exact(&mut pixels).map_err(text)?;
            let Some((_, delay)) = times.next_if(|(next, _)| *next == index) else {
                continue;
            };
            let mut frame = changed_part(&pixels, &before, &mut shown, size, |pixel| {
                colors.index_of(pixel) as u8
            });
            frame.delay = delay;
            encoder.write_frame(&frame).map_err(text)?;
            before.clone_from(&pixels);
        }
        let mut writer = encoder.into_inner().map_err(text)?;
        writer.flush().map_err(text)?;
        drop(writer);
        file.persist(out).map(drop).map_err(text)
    }
}

/// The rectangle that differs from what is `shown`, where equal pixels stay clear.
fn changed_part(
    pixels: &[u8],
    before: &[u8],
    shown: &mut [u8],
    size: CanvasDims,
    color: impl Fn(&[u8]) -> u8,
) -> gif::Frame<'static> {
    let width = size.width as usize;
    let mut changes = vec![CLEAR; shown.len()];
    let (mut left, mut top, mut right, mut bottom) = (width, size.height as usize, 0, 0);
    for (at, pixel) in pixels.chunks_exact(4).enumerate() {
        if before.get(at * 4..at * 4 + 4) == Some(pixel) {
            continue;
        }
        let new = color(pixel);
        if new != shown[at] {
            shown[at] = new;
            changes[at] = new;
            let (x, y) = (at % width, at / width);
            (left, right) = (left.min(x), right.max(x + 1));
            (top, bottom) = (top.min(y), bottom.max(y + 1));
        }
    }
    if right == 0 {
        // A GIF has no empty pictures.
        (left, top, right, bottom) = (0, 0, 1, 1);
    }
    let part = (top..bottom)
        .flat_map(|y| &changes[y * width + left..y * width + right])
        .copied()
        .collect::<Vec<_>>();
    let (part_width, part_height) = ((right - left) as u16, (bottom - top) as u16);
    gif::Frame {
        left: left as u16,
        top: top as u16,
        dispose: gif::DisposalMethod::Keep,
        ..gif::Frame::from_indexed_pixels(part_width, part_height, part, Some(CLEAR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: CanvasDims = CanvasDims {
        width: 64,
        height: 48,
    };

    fn plan(out: PathBuf, repeat: u32) -> Result<Plan, String> {
        let request = Request {
            effects: Default::default(),
            out,
            repeat: Some(repeat),
            max_edge: None,
        };
        Plan::new(request, SIZE, 12, 4)
    }

    /// A red square that moves over blue. The second picture stays for two frames.
    fn film(plan: Plan) -> Result<Value, String> {
        let writer = start(plan.clone());
        for frame in 0..plan.total() {
            let picture = if frame % 4 == 2 {
                Picture::Same
            } else {
                let left = frame % 4 * 10;
                let pixels = (0..SIZE.height)
                    .flat_map(|y| (0..SIZE.width).map(move |x| (x, y)))
                    .flat_map(|(x, y)| {
                        let square = (left..left + 16).contains(&x) && (16..32).contains(&y);
                        if square {
                            [220, 30, 20, 255]
                        } else {
                            [20, 60, 200, 255]
                        }
                    })
                    .collect::<Vec<u8>>();
                let row = SIZE.width as usize * 4;
                let mut padded = Vec::new();
                for line in pixels.chunks(row) {
                    padded.extend_from_slice(line);
                    padded.resize(padded.len() + SIZE.readback_padded_row() as usize - row, 0);
                }
                let (send, pixels) = mpsc::channel();
                send.send(Ok(padded)).unwrap();
                Picture::New(pixels)
            };
            writer.pictures.send(picture).map_err(text)?;
        }
        writer.result.recv().unwrap()
    }

    #[test]
    fn animated_light_checks_keys_and_wraps() {
        let mut fx = Effects {
            transparent: true,
            light_keys: vec![
                LightKey {
                    frame: 1,
                    angle: 350.,
                    elevation: 10.,
                    tilt: [-8., 0.],
                },
                LightKey {
                    frame: 3,
                    angle: 10.,
                    elevation: 50.,
                    tilt: [8., 10.],
                },
            ],
        };
        assert!(fx.validate(3, Kind::Images).is_ok());
        assert!(fx.validate(3, Kind::Gif).is_err());
        let mid = fx.at(2).unwrap();
        assert_eq!(mid.angle, 0.);
        assert_eq!(mid.elevation, 30.);
        assert_eq!(mid.tilt, [0., 5.]);
        fx.light_keys.reverse();
        assert!(fx.validate(3, Kind::Images).is_err());
    }
    #[test]
    fn gifs_loop_with_even_time() {
        // 12 frames a second don't divide evenly, but a second still takes a second.
        let times = gif_times(&[1; 12], 12);
        assert_eq!(times.iter().map(|(_, time)| *time).sum::<u16>(), 100);
        assert!(times.iter().all(|(_, time)| (8..=9).contains(time)));
        assert_eq!(gif_times(&[2, 1], 10), [(0, 20), (1, 10)]);
        let fast = gif_times(&[1; 60], 60);
        assert!(fast.len() < 60 && fast.iter().all(|(_, time)| *time >= 2));
        assert_eq!(fast.iter().map(|(_, time)| *time).sum::<u16>(), 100);

        let folder = tempfile::tempdir().unwrap();
        let out = folder.path().join("film.gif");
        film(plan(out.clone(), 1).unwrap()).unwrap();
        let mut options = gif::DecodeOptions::new();
        options.set_color_output(gif::ColorOutput::RGBA);
        let mut gif = options.read_info(File::open(&out).unwrap()).unwrap();
        assert_eq!(gif.repeat(), gif::Repeat::Infinite);
        let mut frames = Vec::new();
        while let Some(frame) = gif.read_next_frame().unwrap() {
            frames.push((frame.left, frame.width, frame.delay));
        }
        // Only what the square covered or uncovered is written again.
        assert_eq!(frames, [(0, 64, 8), (0, 26, 17), (10, 36, 8)]);
    }

    #[test]
    fn numbered_images_have_every_frame() {
        let folder = tempfile::tempdir().unwrap();
        let out = folder.path().join("film");
        film(plan(out.clone(), 1).unwrap()).unwrap();
        let bytes = |number| std::fs::read(out.join(format!("frame-{number:04}.png"))).unwrap();
        assert!(bytes(2) == bytes(3) && bytes(1) != bytes(2) && bytes(3) != bytes(4));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 4);
        assert!(plan(out, 1).unwrap_err().contains("already has"));
    }

    #[test]
    fn stopping_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["film", "film.gif", "film.mp4"] {
            let writer = start(plan(folder.path().join(name), 1).unwrap());
            drop(writer.pictures);
            assert!(writer.result.recv().unwrap().is_err());
        }
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn unclear_requests_are_refused() {
        for (name, repeat) in [("film.avi", 1), ("film.gif", 2), ("film.mp4", 0)] {
            assert!(plan(name.into(), repeat).is_err(), "{name}");
        }
        assert_eq!(plan("film.MP4".into(), 3).unwrap().total(), 12);
    }

    #[cfg(windows)]
    #[test]
    fn videos_repeat() {
        let folder = tempfile::tempdir().unwrap();
        let out = folder.path().join("film.mp4");
        let report = film(plan(out.clone(), 3).unwrap()).unwrap();
        assert_eq!(
            (&report["frames"], &report["seconds"]),
            (&12.into(), &1.0.into())
        );
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[4..8], b"ftyp");
        assert!(bytes.windows(4).any(|part| part == b"avc1"));
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}

/// Stream temporary poses through the same animated image and video encoders.
pub(crate) struct Stream {
    plan: Plan,
    writer: Option<Writer>,
    pending: std::collections::VecDeque<std::thread::JoinHandle<Result<(), String>>>,
}
impl Stream {
    pub(crate) fn validate(
        request: Request,
        canvas: CanvasDims,
        fps: u32,
        frames: u32,
        first: u32,
    ) -> Result<Plan, String> {
        let out = request.out.clone();
        let images = Kind::of(&out)? == Kind::Images;
        if first > 1 && !images {
            return Err("Resume requires numbered PNG output".into());
        }
        if !images && out.exists() {
            return Err("Choose a new film filename".into());
        }
        let plan = Plan::checked(request, canvas, fps, frames, first > 1)?;
        if images && first > 1 {
            for n in 1..first {
                let path = out.join(format!("frame-{n:04}.png"));
                let mut png = png::Decoder::new(BufReader::new(File::open(path).map_err(text)?))
                    .read_info()
                    .map_err(text)?;
                let size = plan.size;
                if png.info().width != size.width || png.info().height != size.height {
                    return Err("Resume frame dimensions differ".into());
                }
                while png.next_row().map_err(text)?.is_some() {}
                png.finish().map_err(text)?;
            }
        }

        if images {
            for n in first..=frames {
                if plan.out.join(format!("frame-{n:04}.png")).exists() {
                    return Err(format!("Frame {n} already exists"));
                }
            }
        }
        Ok(plan)
    }
    pub(crate) fn new(
        request: Request,
        canvas: CanvasDims,
        fps: u32,
        frames: u32,
        first: u32,
    ) -> Result<Self, String> {
        let plan = Self::validate(request, canvas, fps, frames, first)?;
        let images = plan.kind == Kind::Images;
        if images {
            std::fs::create_dir_all(&plan.out).map_err(text)?;
        }
        let writer = (!images).then(|| start(plan.clone()));
        Ok(Self {
            plan,
            writer,
            pending: Default::default(),
        })
    }
    fn join_one(&mut self) -> Result<(), String> {
        if let Some(h) = self.pending.pop_front() {
            h.join().map_err(|_| "Frame writer stopped")??;
        }
        Ok(())
    }
    pub(crate) fn frame(
        &mut self,
        n: u32,
        paint: &mut PaintGpu,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<(), String> {
        let mut encoder = device.create_command_encoder(&Default::default());
        let key = self.plan.effects.at(n);
        let copy = paint.readback_film(
            device,
            queue,
            &mut encoder,
            self.plan.effects.transparent,
            key.map(|k| (k.angle, k.elevation, k.tilt)),
        );
        queue.submit([encoder.finish()]);
        let rx = PaintGpu::map_bytes_async(copy);
        let _ = device.poll(wgpu::Maintain::Wait);
        if let Some(writer) = &self.writer {
            return writer.pictures.send(Picture::New(rx)).map_err(|_| {
                writer
                    .result
                    .recv()
                    .ok()
                    .and_then(Result::err)
                    .unwrap_or_else(|| "Film writer stopped".into())
            });
        }
        if self.pending.len() == 2 {
            self.join_one()?;
        }
        let plan = self.plan.clone();
        self.pending.push_back(std::thread::spawn(move || {
            let pixels = gpu::unpad_rgba(&rx.recv().map_err(text)??, plan.canvas);
            let pixels = if plan.size == plan.canvas {
                pixels
            } else if plan.effects.transparent {
                gpu::scale_alpha(&pixels, plan.canvas, plan.size)
            } else {
                gpu::downsample_rgba(&pixels, plan.canvas, plan.size)
            };
            let tmp = tempfile::NamedTempFile::new_in(&plan.out)
                .map_err(text)?
                .into_temp_path();
            gpu::write_png_sized(&tmp, &pixels, plan.size, true).map_err(text)?;
            tmp.persist_noclobber(plan.out.join(format!("frame-{n:04}.png")))
                .map_err(text)?;
            Ok(())
        }));
        Ok(())
    }
    pub(crate) fn finish(mut self) -> Result<Value, String> {
        if let Some(writer) = self.writer.take() {
            drop(writer.pictures);
            return writer.result.recv().map_err(text)?;
        }
        while !self.pending.is_empty() {
            self.join_one()?;
        }
        Ok(
            json!({"out":self.plan.out,"frames":self.plan.frames,"fps":self.plan.fps,"width":self.plan.size.width,"height":self.plan.size.height}),
        )
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        while let Some(h) = self.pending.pop_front() {
            let _ = h.join();
        }
    }
}

#[cfg(windows)]
fn available_bytes(folder: &Path) -> Result<u64, String> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut bytes = 0;
    // SAFETY: path is NUL terminated and bytes is valid for the duration of the call.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut bytes,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error().to_string())
    } else {
        Ok(bytes)
    }
}
#[cfg(not(windows))]
fn available_bytes(_: &Path) -> Result<u64, String> {
    Err("Disk probe requires Windows".into())
}
