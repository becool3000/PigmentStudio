//! Glass plates: sheets of paint that lie over each other and slide on their own.
//!
//! The first plate is the board, the opaque canvas at the back. Every other plate is clear
//! glass and keeps each of its coats as a separate film of wet paint. Laying the films over
//! each other from the back, and drying in between, runs the same optics as painting them in
//! place. The colors stay right when something moves behind a thin coat.
//!
//! One plate at a time is on the easel, which is the [`PaintGpu`] that brushes work on. Each
//! plate has its own palette, brushes, recording and undo steps, so repainting one never
//! touches another. A second canvas shows the stack.

use crate::{
    gpu::{
        CanvasDims, Coats, Command, Desk, Film, Ground, PaintGpu, UndoHistory, BRUSH_BYTES,
        MAX_COMMANDS,
    },
    recording::{RecordedEvent, Recording},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

pub const BOARD: &str = "board";
const MOST_PLATES: usize = 16;
/// The stack needs about 208 bytes of graphics memory for every pixel.
const LARGEST_CANVAS: u64 = 2048 * 2048;

/// What a user of the plates keeps for each plate besides its paint.
pub trait PerPlate {
    /// For a new plate with the same jars and clean brushes.
    fn for_new_plate(&self) -> Self;
    fn jars(&self) -> Vec<bool>;
    /// `state` is the content of [`Desk::state`].
    fn open(jars: &[bool], state: &[u8]) -> Self;
}

/// Without anything to keep, for paintings outside the workbench.
impl PerPlate for () {
    fn for_new_plate(&self) {}
    fn jars(&self) -> Vec<bool> {
        Vec::new()
    }
    fn open(_: &[bool], _: &[u8]) {}
}

struct Plate<E> {
    id: String,
    name: String,
    visible: bool,
    /// How far the glass slid, in canvas pixels.
    offset: [i32; 2],
    /// The palette that the recording starts with. The board starts with the full cabinet.
    start: Option<Arc<Desk>>,
    /// `None` while the plate is on the easel.
    parked: Option<Parked<E>>,
}

struct Parked<E> {
    /// `None` for the board.
    coats: Option<Coats>,
    wet: Option<Arc<Film>>,
    ground: Option<Ground>,
    desk: Desk,
    history: UndoHistory,
    recording: Recording,
    extra: E,
}

/// The easel and everything that changes along with the plate on it.
pub struct Easel<'a, E> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub paint: &'a mut PaintGpu,
    pub recording: &'a mut Recording,
    pub extra: &'a mut E,
}

#[derive(Clone, Debug)]
pub enum PlateRequest {
    List,
    Add {
        name: Option<String>,
        above: Option<String>,
    },
    Select {
        plate: String,
    },
    Change {
        plate: String,
        change: PlateChange,
    },
    Delete {
        plate: String,
    },
    Restore,
}

#[derive(Clone, Debug, Default)]
pub struct PlateChange {
    pub name: Option<String>,
    pub visible: Option<bool>,
    pub offset: Option<[i32; 2]>,
    /// Lay the plate directly over this one.
    pub above: Option<String>,
}

/// A plate as a list shows it.
pub struct PlateInfo<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub visible: bool,
    pub active: bool,
}

pub struct Plates<E> {
    /// From the back to the front. The board comes first.
    list: Vec<Plate<E>>,
    active: usize,
    /// The plate deleted last, and its place.
    removed: Option<(usize, Plate<E>)>,
    view: Option<PaintGpu>,
    /// The whole stack has to be shown again.
    stale: bool,
    named: usize,
}

impl<E> Default for Plates<E> {
    fn default() -> Self {
        Self {
            list: vec![Plate {
                id: BOARD.into(),
                name: "Board".into(),
                visible: true,
                offset: [0, 0],
                start: None,
                parked: None,
            }],
            active: 0,
            removed: None,
            view: None,
            stale: true,
            named: 0,
        }
    }
}

fn moved(bounds: [u32; 4], offset: [i32; 2], dims: CanvasDims) -> Option<[u32; 4]> {
    let along = |start: u32, length: u32, by: i32, end: u32| {
        let from = i64::from(start) + i64::from(by);
        let to = (from + i64::from(length)).min(i64::from(end));
        let from = from.max(0);
        (from < to).then(|| (from as u32, (to - from) as u32))
    };
    let (x, width) = along(bounds[0], bounds[2], offset[0], dims.width)?;
    let (y, height) = along(bounds[1], bounds[3], offset[1], dims.height)?;
    Some([x, y, width, height])
}

fn overlap(a: [u32; 4], b: [u32; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// The commands that show dried coats and wet paint, starting on clear glass or a ground.
fn stack(
    part: [u32; 4],
    dims: CanvasDims,
    ground: Option<Ground>,
    films: Vec<(Arc<Film>, [i32; 2])>,
) -> Vec<Command> {
    let mut commands = vec![Command::ClearPart(part)];
    commands.extend(ground.map(|ground| Command::LayGround(ground, part)));
    let mut films: Vec<_> = films
        .into_iter()
        .filter(|(film, offset)| {
            moved(film.bounds(), *offset, dims).is_some_and(|bounds| overlap(bounds, part))
        })
        .collect();
    // One submission holds a limited number of commands. Coats this deep are buried.
    films.drain(..films.len().saturating_sub(MAX_COMMANDS / 2 - 2));
    for (index, (film, offset)) in films.into_iter().enumerate() {
        if index > 0 {
            commands.push(Command::DryPart(part));
        }
        commands.push(Command::LayFilm(film, offset, part));
    }
    commands
}

/// Ink and charcoal lie over all plates, so they can't go on a sheet between others.
pub fn check_event(event: &RecordedEvent, plates_used: bool, on_glass: bool) -> Result<(), String> {
    match event {
        RecordedEvent::Stroke { ink: true, .. } if plates_used => {
            Err("Ink doesn't work with glass plates yet.".into())
        }
        RecordedEvent::Stroke { charcoal: true, .. } | RecordedEvent::ClearSketch if on_glass => {
            Err("Charcoal belongs to the board. Select the board first.".into())
        }
        RecordedEvent::ImportUnderlayer { .. } if on_glass => {
            Err("An underlayer belongs to the board. Select the board first.".into())
        }
        _ => Ok(()),
    }
}

impl<E: PerPlate> Plates<E> {
    /// False for an ordinary painting without glass.
    pub fn in_use(&self) -> bool {
        self.list.len() > 1 || !self.list[0].visible
    }

    pub fn on_glass(&self) -> bool {
        self.active > 0
    }

    pub fn check_event(&self, event: &RecordedEvent) -> Result<(), String> {
        check_event(event, self.in_use(), self.on_glass())
    }

    /// How far the plate on the easel slid.
    pub fn offset(&self) -> [i32; 2] {
        self.list[self.active].offset
    }

    pub fn active_is_visible(&self) -> bool {
        self.list[self.active].visible
    }

    pub fn active_id(&self) -> &str {
        &self.list[self.active].id
    }

    /// The palette that the recording of the plate on the easel starts with.
    pub fn start(&self) -> Option<Arc<Desk>> {
        self.list[self.active].start.clone()
    }

    pub fn can_restore(&self) -> bool {
        self.removed.is_some()
    }

    pub fn infos(&self) -> impl DoubleEndedIterator<Item = PlateInfo<'_>> + ExactSizeIterator {
        self.list
            .iter()
            .enumerate()
            .map(|(index, plate)| PlateInfo {
                id: &plate.id,
                name: &plate.name,
                visible: plate.visible,
                active: index == self.active,
            })
    }

    /// The recordings of the plates that are not on the easel.
    pub fn parked_recordings(&self) -> impl Iterator<Item = &Recording> {
        self.list
            .iter()
            .filter_map(|plate| Some(&plate.parked.as_ref()?.recording))
    }

    fn describe(&self, recording: &Recording) -> Value {
        let strokes = |recording: &Recording| {
            let painted = |event: &&RecordedEvent| {
                matches!(event, RecordedEvent::Stroke { samples, .. }
                    | RecordedEvent::Splatter { samples, .. } if !samples.is_empty())
            };
            recording.events.iter().filter(painted).count()
        };
        let plates: Vec<_> = self
            .list
            .iter()
            .map(|plate| {
                let recording = plate
                    .parked
                    .as_ref()
                    .map_or(recording, |parked| &parked.recording);
                json!({
                    "id": plate.id, "name": plate.name, "visible": plate.visible,
                    "offset": plate.offset, "strokes": strokes(recording),
                })
            })
            .collect();
        json!({"active": self.active_id(), "back_to_front": plates})
    }

    fn find(&self, id: &str) -> Result<usize, String> {
        self.list
            .iter()
            .position(|plate| plate.id == id)
            .ok_or_else(|| {
                let ids: Vec<_> = self.list.iter().map(|plate| plate.id.as_str()).collect();
                format!(
                    "There is no plate '{id}'. The plates are {}.",
                    ids.join(", ")
                )
            })
    }

    /// Does what the request says, or fails and changes nothing. Returns all plates.
    ///
    /// The canvas must have no commands waiting.
    pub fn run(&mut self, request: PlateRequest, easel: Easel<'_, E>) -> Result<Value, String> {
        let recording = match request {
            PlateRequest::List => easel.recording,
            PlateRequest::Add { name, above } => self.add(name, above, easel)?,
            PlateRequest::Select { plate } => {
                let index = self.find(&plate)?;
                self.list[index].visible = true;
                self.stale = true;
                self.switch(index, easel)
            }
            PlateRequest::Change { plate, change } => {
                self.change(&plate, change)?;
                easel.recording
            }
            PlateRequest::Delete { plate } => {
                let index = self.find(&plate)?;
                if index == 0 {
                    return Err("The board can't be deleted. Hide or clear it instead.".into());
                }
                let recording = if index == self.active {
                    self.switch(index - 1, easel)
                } else {
                    easel.recording
                };
                self.removed = Some((index, self.list.remove(index)));
                self.active -= usize::from(self.active > index);
                self.stale = true;
                recording
            }
            PlateRequest::Restore => {
                let (index, plate) = self
                    .removed
                    .take()
                    .ok_or("There is no deleted plate to bring back.")?;
                let index = index.min(self.list.len());
                self.list.insert(index, plate);
                self.active += usize::from(self.active >= index);
                self.stale = true;
                easel.recording
            }
        };
        Ok(self.describe(recording))
    }

    fn add<'a>(
        &mut self,
        name: Option<String>,
        above: Option<String>,
        easel: Easel<'a, E>,
    ) -> Result<&'a mut Recording, String> {
        let dims = easel.paint.dims;
        if u64::from(dims.width) * u64::from(dims.height) > LARGEST_CANVAS {
            return Err("Glass plates need a canvas of at most 2048 × 2048 pixels.".into());
        }
        if self.list.len() >= MOST_PLATES {
            return Err(format!("A painting has at most {MOST_PLATES} plates."));
        }
        if self.list.len() == 1 {
            for event in &easel.recording.events {
                check_event(event, true, false)
                    .map_err(|_| "Glass plates don't work in a painting with ink yet.")?;
            }
        }
        let below = match above {
            Some(id) => self.find(&id)?,
            None => self.active,
        };
        self.named += 1;
        while self
            .list
            .iter()
            .chain(self.removed.iter().map(|(_, plate)| plate))
            .any(|plate| plate.id == format!("plate-{}", self.named))
        {
            self.named += 1;
        }
        let name = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format!("Plate {}", self.named));
        let mut encoder = easel.device.create_command_encoder(&Default::default());
        let start = Arc::new(easel.paint.keep_desk(&mut encoder, true));
        let desk = Desk {
            palette: start.palette.clone(),
            state: start.state.clone(),
        };
        easel.queue.submit([encoder.finish()]);
        let plate = Plate {
            id: format!("plate-{}", self.named),
            name,
            visible: true,
            offset: [0, 0],
            start: Some(start),
            parked: Some(Parked {
                coats: Some(Coats::default()),
                wet: None,
                ground: None,
                desk,
                history: UndoHistory::default(),
                recording: Recording {
                    canvas_width: Some(dims.width),
                    canvas_height: Some(dims.height),
                    tile: Some(easel.paint.tile),
                    ..Default::default()
                },
                extra: easel.extra.for_new_plate(),
            }),
        };
        self.list.insert(below + 1, plate);
        self.active += usize::from(self.active > below);
        self.stale = true;
        Ok(self.switch(below + 1, easel))
    }

    fn change(&mut self, id: &str, change: PlateChange) -> Result<(), String> {
        let index = self.find(id)?;
        if index == 0 && (change.offset.is_some() || change.above.is_some()) {
            return Err(
                "The board stays at the back and doesn't slide. Paint a moving background on \
                 a glass plate."
                    .into(),
            );
        }
        let above = change
            .above
            .as_ref()
            .map(|above| self.find(above))
            .transpose()?;
        if above == Some(index) {
            return Err("A plate can't lie over itself.".into());
        }
        let plate = &mut self.list[index];
        if let Some(name) = change.name.filter(|name| !name.trim().is_empty()) {
            plate.name = name.trim().to_owned();
        }
        plate.visible = change.visible.unwrap_or(plate.visible);
        plate.offset = change.offset.unwrap_or(plate.offset);
        if let Some(above) = above {
            let active = self.active_id().to_owned();
            let plate = self.list.remove(index);
            self.list.insert(above + usize::from(above < index), plate);
            self.active = self.find(&active)?;
        }
        self.stale = true;
        Ok(())
    }

    /// Slides the plate on the easel.
    pub fn slide(&mut self, offset: [i32; 2]) {
        if self.on_glass() {
            self.list[self.active].offset = offset;
            self.stale = true;
        }
    }

    /// Puts the plate at `index` on the easel and sets the current one aside.
    fn switch<'a>(&mut self, index: usize, easel: Easel<'a, E>) -> &'a mut Recording {
        let Some(next) = self.list[index].parked.take() else {
            return easel.recording;
        };
        let paint = easel.paint;
        let whole = paint.dims.canvas_bounds();
        let mut encoder = easel.device.create_command_encoder(&Default::default());
        let coats = paint.coats().cloned();
        let painted = coats.as_ref().map_or(Some(whole), |coats| coats.painted);
        let wet = painted.map(|part| Arc::new(paint.film(&mut encoder, part)));
        let ground = coats.is_none().then(|| paint.keep_ground(&mut encoder));
        let desk = paint.keep_desk(&mut encoder, false);
        let history = paint.take_history();

        let mut commands = vec![Command::ClearPart(whole)];
        commands.extend(next.ground.map(|ground| Command::LayGround(ground, whole)));
        for film in next.coats.iter().flat_map(|coats| &coats.dried) {
            commands.push(Command::LayFilm(film.clone(), [0, 0], whole));
            commands.push(Command::DryPart(whole));
        }
        commands.extend(next.wet.map(|wet| Command::LayFilm(wet, [0, 0], whole)));
        commands.push(Command::LoadDesk(Arc::new(next.desk)));
        commands.push(Command::SetCoats(next.coats));
        for commands in commands.chunks(MAX_COMMANDS) {
            paint.encode(easel.device, easel.queue, &mut encoder, commands);
            easel.queue.submit([encoder.finish()]);
            encoder = easel.device.create_command_encoder(&Default::default());
        }
        paint.put_history(next.history);

        // The light belongs to the whole painting.
        let lighting = easel.recording.lighting.clone();
        let recording = std::mem::replace(easel.recording, next.recording);
        easel.recording.lighting = lighting;
        let extra = std::mem::replace(easel.extra, next.extra);
        self.list[self.active].parked = Some(Parked {
            coats,
            wet,
            ground,
            desk,
            history,
            recording,
            extra,
        });
        self.active = index;
        self.stale = true;
        easel.recording
    }

    /// Shows the latest paint in the stack. Submit `encoder` after the paint it shows.
    ///
    /// Returns true if the stack has a new canvas to show.
    pub fn refresh(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        paint: &mut PaintGpu,
    ) -> bool {
        let touched = paint.take_touched();
        if !self.in_use() {
            self.view = None;
            return false;
        }
        let dims = paint.dims;
        let is_new = self.view.is_none();
        let mut view = self.view.take().unwrap_or_else(|| {
            let mut view = paint.stack_view();
            // The window's texture has to exist before the first picture.
            view.display_view();
            view
        });
        let part = if self.stale || is_new {
            Some(dims.canvas_bounds())
        } else {
            touched.and_then(|touched| moved(touched, self.offset(), dims))
        };
        if let Some(part) = part {
            view.look_like(paint);
            let commands = self.show(paint, part);
            view.encode(device, queue, encoder, &commands);
        }
        self.view = Some(view);
        self.stale = false;
        is_new
    }

    fn show(&self, paint: &PaintGpu, part: [u32; 4]) -> Vec<Command> {
        let mut board = None;
        let mut films = Vec::new();
        for plate in self.list.iter().filter(|plate| plate.visible) {
            let (coats, wet, ground) = match &plate.parked {
                Some(parked) => (
                    parked.coats.as_ref(),
                    parked.wet.clone(),
                    parked.ground.clone(),
                ),
                None => {
                    let coats = paint.coats();
                    let bare = coats.is_some_and(|coats| coats.painted.is_none());
                    let wet = (!bare).then(|| Arc::new(paint.live_film()));
                    let ground = coats.is_none().then(|| paint.live_ground());
                    (coats, wet, ground)
                }
            };
            board = board.or(ground);
            let dried = coats.iter().flat_map(|coats| coats.dried.iter().cloned());
            films.extend(dried.chain(wet).map(|film| (film, plate.offset)));
        }
        stack(part, paint.dims, board, films)
    }

    /// The canvas to look at: the stack, or the painting itself without plates.
    ///
    /// Call [`Plates::refresh`] first.
    pub fn shown<'a>(&'a mut self, paint: &'a mut PaintGpu) -> &'a mut PaintGpu {
        match &mut self.view {
            Some(view) => {
                view.look_like(paint);
                view
            }
            None => paint,
        }
    }

    /// [`Plates::refresh`] and [`Plates::shown`] in one, outside of the frame loop.
    pub fn show_now<'a>(
        &'a mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        paint: &'a mut PaintGpu,
    ) -> &'a mut PaintGpu {
        let mut encoder = device.create_command_encoder(&Default::default());
        self.refresh(device, queue, &mut encoder, paint);
        queue.submit([encoder.finish()]);
        self.shown(paint)
    }

    /// Describes the plates for a project file and copies the paint that only they hold.
    /// `None` without plates.
    pub fn save(
        &self,
        paint: &PaintGpu,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<(PlatesMeta, Vec<wgpu::Buffer>)> {
        if !self.in_use() {
            return None;
        }
        let mut parts = Vec::new();
        let mut plates = Vec::new();
        for plate in &self.list {
            let coats = match &plate.parked {
                Some(parked) => parked.coats.as_ref(),
                None => paint.coats(),
            };
            let dried = coats.map_or(&[][..], |coats| &coats.dried);
            let desk = |desk: &Desk| [desk.palette.clone(), desk.state.clone()];
            parts.extend(plate.start.as_deref().map(desk).into_iter().flatten());
            parts.extend(dried.iter().map(|film| film.buffer().clone()));
            if let Some(parked) = &plate.parked {
                parts.extend(parked.wet.iter().map(|film| film.buffer().clone()));
                if let Some(ground) = &parked.ground {
                    parts.push(ground.dry_canvas.clone());
                    parts.push(ground.dry_substrate.clone());
                }
                parts.extend(desk(&parked.desk));
            }
            plates.push(PlateMeta {
                id: plate.id.clone(),
                name: plate.name.clone(),
                visible: plate.visible,
                offset: plate.offset,
                dried: dried.iter().map(|film| film.bounds()).collect(),
                wet: match &plate.parked {
                    Some(parked) => parked.wet.as_ref().map(|film| film.bounds()),
                    None => coats.and_then(|coats| coats.painted),
                },
                recording: plate.parked.as_ref().map(|parked| parked.recording.clone()),
                jars: plate
                    .parked
                    .as_ref()
                    .map(|parked| parked.extra.jars())
                    .unwrap_or_default(),
            });
        }
        let parts = parts
            .into_iter()
            .map(|part| {
                let copy = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Plate readback"),
                    size: part.size(),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                encoder.copy_buffer_to_buffer(&part, 0, &copy, 0, part.size());
                copy
            })
            .collect();
        let meta = PlatesMeta {
            plates,
            parts: Vec::new(),
        };
        Some((meta, parts))
    }

    /// Sets up the plates of a project file. Returns the coats of the plate on the easel,
    /// for [`Command::SetCoats`] after the project was loaded.
    pub fn open(&mut self, device: &wgpu::Device, meta: PlatesMeta) -> Option<Coats> {
        let mut parts = meta.parts.into_iter();
        let mut part = || parts.next().unwrap_or_default();
        let mut on_easel = None;
        self.list.clear();
        for (index, plate) in meta.plates.into_iter().enumerate() {
            let start = (index > 0).then(|| Arc::new(Desk::open(device, &part(), &part())));
            let dried = plate
                .dried
                .iter()
                .map(|bounds| Arc::new(Film::open(device, *bounds, &part())))
                .collect();
            let coats = (index > 0).then_some(Coats {
                dried,
                painted: plate.wet,
            });
            let parked = if let Some(recording) = plate.recording {
                let wet = plate
                    .wet
                    .map(|bounds| Arc::new(Film::open(device, bounds, &part())));
                let ground = (index == 0).then(|| Ground::open(device, &part(), &part()));
                let (palette, state) = (part(), part());
                Some(Parked {
                    coats,
                    wet,
                    ground,
                    desk: Desk::open(device, &palette, &state),
                    history: UndoHistory::default(),
                    extra: E::open(&plate.jars, &state),
                    recording,
                })
            } else {
                self.active = index;
                on_easel = coats;
                None
            };
            self.list.push(Plate {
                id: plate.id,
                name: plate.name,
                visible: plate.visible,
                offset: plate.offset,
                start,
                parked,
            });
        }
        self.removed = None;
        self.view = None;
        self.stale = true;
        on_easel
    }
}

/// The plates of a project file, from the back to the front.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlatesMeta {
    plates: Vec<PlateMeta>,
    /// The paint of the plates in the order of [`PlatesMeta::part_sizes`]. It lies outside
    /// of the description.
    #[serde(skip)]
    pub parts: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PlateMeta {
    id: String,
    name: String,
    visible: bool,
    offset: [i32; 2],
    /// The bounds of the dried films.
    dried: Vec<[u32; 4]>,
    /// The bounds of the wet film.
    wet: Option<[u32; 4]>,
    /// The plate on the easel has none, because the project holds it.
    recording: Option<Recording>,
    #[serde(default)]
    jars: Vec<bool>,
}

impl PlatesMeta {
    /// The sizes of the parts in bytes. Fails if the description makes no sense.
    pub fn part_sizes(&self, dims: CanvasDims) -> Result<Vec<usize>, String> {
        let broken = || "Corrupt plates in .pigment file.".to_owned();
        let on_easel = self.plates.iter().filter(|plate| plate.recording.is_none());
        if self.plates.len() > MOST_PLATES || on_easel.count() != 1 {
            return Err(broken());
        }
        let film = |bounds: &[u32; 4]| {
            let [x, y, width, height] = bounds.map(u64::from);
            let inside = x + width <= u64::from(dims.width) && y + height <= u64::from(dims.height);
            (inside && width > 0 && height > 0)
                .then(|| Film::size(*bounds))
                .ok_or_else(broken)
        };
        let desk = [Desk::palette_size(dims), BRUSH_BYTES];
        let mut sizes = Vec::new();
        for (index, plate) in self.plates.iter().enumerate() {
            if index > 0 {
                sizes.extend(desk);
            }
            for bounds in &plate.dried {
                sizes.push(film(bounds)?);
            }
            if plate.recording.is_some() {
                if let Some(bounds) = &plate.wet {
                    sizes.push(film(bounds)?);
                }
                if index == 0 {
                    sizes.extend([dims.dry_bytes(), dims.substrate_bytes()]);
                }
                sizes.extend(desk);
            }
        }
        Ok(sizes.into_iter().map(|size| size as usize).collect())
    }
}

#[cfg(test)]
pub fn stack_films(dims: CanvasDims, films: Vec<(Arc<Film>, [i32; 2])>) -> Vec<Command> {
    stack(dims.canvas_bounds(), dims, None, films)
}
