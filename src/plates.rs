//! Glass plates: sheets of paint that lie over each other and slide on their own.
//!
//! The first plate is the board, the opaque canvas at the back. Every other plate is clear
//! glass and keeps each of its coats as a separate film of wet paint. Laying the films over
//! each other from the back, and drying in between, runs the same optics as painting them in
//! place. The colors stay right when something moves behind a thin coat.
//!
//! A glass plate has one or more drawings that follow each other in a film. The board stays
//! the same in the whole film.
//!
//! One drawing at a time is on the easel, which is the [`PaintGpu`] that brushes work on. Each
//! drawing has its own palette, brushes, recording and undo steps, so repainting one never
//! touches another. A second canvas shows the stack.

mod file;
mod film;
pub mod onion;

pub use file::PlatesMeta;
pub use film::{DrawingChange, FASTEST};

use crate::{
    camera::{self, Camera, KeyRequest, Pose},
    gpu::{CanvasDims, Coats, Command, Desk, Film, Ground, PaintGpu, UndoHistory, STEP_COMMANDS},
    in_betweens,
    lens::{Lens, Sheet},
    recording::{RecordedEvent, Recording},
};
use serde_json::Value;
use std::sync::Arc;

pub const BOARD: &str = "board";
const MOST_PLATES: usize = 16;
/// The stack needs about 208 bytes of graphics memory for every pixel.
const LARGEST_CANVAS: u64 = 2048 * 2048;
/// Drawings set aside keep their undo steps up to this many drawings and bytes.
const MOST_UNDOABLE: usize = 8;
const MOST_UNDO_BYTES: u64 = 512 << 20;

/// What a user of the plates keeps for each drawing besides its paint.
pub trait PerPlate {
    /// For an empty drawing with the same jars and clean brushes.
    fn for_new_plate(&self) -> Self;
    /// For a copy of the drawing, without its undo steps.
    fn for_copy(&self) -> Self;
    fn forget_undo(&mut self);
    fn jars(&self) -> Vec<bool>;
    /// `state` is the content of [`Desk::state`].
    fn open(jars: &[bool], state: &[u8]) -> Self;
    /// The saved paint already contains every event in this drawing.
    fn restored(&mut self, _recording: &mut Recording) {}
}

/// Without anything to keep, for paintings outside the workbench.
impl PerPlate for () {
    fn for_new_plate(&self) {}
    fn for_copy(&self) {}
    fn forget_undo(&mut self) {}
    fn jars(&self) -> Vec<bool> {
        Vec::new()
    }
    fn open(_: &[bool], _: &[u8]) {}
}

struct Plate<E> {
    id: String,
    name: String,
    visible: bool,
    /// How far the glass slid with all its drawings, in canvas pixels.
    offset: [i32; 2],
    /// How far away it is for the camera. 1 follows the camera.
    distance: f32,
    /// In the order of the film. Never empty, and always one for the board.
    drawings: Vec<Drawing<E>>,
}

struct Drawing<E> {
    id: String,
    /// The number of frames that show it before the next one.
    hold: u32,
    /// How far this drawing slid on its plate.
    offset: [i32; 2],
    /// The palette that the recording starts with. The board starts with the full cabinet.
    start: Option<Arc<Desk>>,
    /// `None` while the drawing is on the easel.
    parked: Option<Parked<E>>,
}

struct Parked<E> {
    /// `None` for the board.
    coats: Option<Coats>,
    wet: Option<Arc<Film>>,
    ground: Option<Ground>,
    desk: Arc<Desk>,
    history: UndoHistory,
    recording: Recording,
    extra: E,
    /// Grows with every drawing that is set aside.
    turn: u64,
}

/// A film and how far it slid.
type Laid = (Arc<Film>, [i32; 2]);

/// The copies that the drawing on the easel came from. What did not change since then is
/// not copied again, so copies of a drawing share their paint.
struct Loaded {
    wet: Option<Arc<Film>>,
    ground: Option<Ground>,
    desk: Arc<Desk>,
}

enum Removed<E> {
    Plate(usize, Plate<E>),
    /// The plate and the place that the drawing had.
    Drawing(String, usize, Drawing<E>),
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
    /// Brings back the plate or drawing deleted last.
    Restore,
    /// Puts an empty drawing, or a copy of one, after the current drawing of the plate or
    /// at `position`.
    AddDrawing {
        plate: Option<String>,
        copy_of: Option<String>,
        position: Option<usize>,
        hold: Option<u32>,
    },
    ChangeDrawing {
        drawing: String,
        change: DrawingChange,
    },
    DeleteDrawing {
        drawing: String,
    },
    /// Goes to a frame, counted from 1, and paints on `plate` there.
    SelectFrame {
        frame: u32,
        plate: Option<String>,
    },
    SetSpeed {
        fps: u32,
    },
    /// Replaces all keys of the camera. None at all takes the camera away.
    SetCamera {
        keys: Vec<KeyRequest>,
    },
    /// Leads from one drawing to another. It takes many steps, so [`in_betweens::Painter`]
    /// does it and not [`Plates::run`].
    AddInBetweens(in_betweens::Request),
}

#[derive(Clone, Debug, Default)]
pub struct PlateChange {
    pub name: Option<String>,
    pub visible: Option<bool>,
    pub offset: Option<[i32; 2]>,
    pub distance: Option<f32>,
    /// Lay the plate directly over this one.
    pub above: Option<String>,
}

/// A plate as a list shows it.
pub struct PlateInfo<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub visible: bool,
    pub active: bool,
    pub distance: f32,
}

pub struct Plates<E> {
    /// From the back to the front. The board comes first.
    list: Vec<Plate<E>>,
    active: usize,
    /// The drawing of the active plate that is on the easel. The frame always shows it.
    current: usize,
    loaded: Option<Loaded>,
    /// The frame to work on, counted from 0.
    frame: u32,
    /// Frames in a second.
    fps: u32,
    /// Another frame to look at, while the easel stays as it is.
    peek: Option<u32>,
    camera: Camera,
    /// Shows the picture through the camera and not as it was painted.
    through: bool,
    lens: Option<Arc<Lens>>,
    removed: Option<Removed<E>>,
    view: Option<PaintGpu>,
    onion: Option<onion::Onion>,
    onion_on: bool,
    /// The tracing was off and has to be done again.
    onion_is_old: bool,
    /// The whole stack has to be shown again.
    stale: bool,
    /// Numbers for new names.
    named: usize,
    drawn: usize,
    turn: u64,
}

impl<E> Default for Plates<E> {
    fn default() -> Self {
        Self {
            list: vec![Plate {
                id: BOARD.into(),
                name: "Board".into(),
                visible: true,
                offset: [0, 0],
                distance: 1.,
                drawings: vec![Drawing {
                    id: BOARD.into(),
                    hold: 1,
                    offset: [0, 0],
                    start: None,
                    parked: None,
                }],
            }],
            active: 0,
            current: 0,
            loaded: None,
            frame: 0,
            fps: film::USUAL_FPS,
            peek: None,
            camera: Camera::default(),
            through: false,
            lens: None,
            removed: None,
            view: None,
            onion: None,
            onion_on: false,
            onion_is_old: false,
            stale: true,
            named: 0,
            drawn: 0,
            turn: 0,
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
    let visible = films.into_iter().filter(|(film, offset)| {
        moved(film.bounds(), *offset, dims).is_some_and(|bounds| overlap(bounds, part))
    });
    for (index, (film, offset)) in visible.enumerate() {
        if index > 0 {
            commands.push(Command::DryPart(part));
        }
        commands.push(Command::LayFilm(film, offset, part));
    }
    commands
}

/// The view shares the fixed foreground ink of the board.
fn check_canvas(dims: CanvasDims, board: &Recording) -> Result<(), String> {
    if u64::from(dims.width) * u64::from(dims.height) > LARGEST_CANVAS {
        return Err(
            "Glass plates and the camera need a canvas of at most 4,194,304 pixels.".into(),
        );
    }
    board
        .events
        .iter()
        .try_for_each(|event| check_event(event, true, false))
}

/// Ink and charcoal lie over all plates, so they can't go on a sheet between others.
pub fn check_event(event: &RecordedEvent, plates_used: bool, on_glass: bool) -> Result<(), String> {
    match event {
        RecordedEvent::Stroke { ink: true, .. } if plates_used && on_glass => {
            Err("Select the board for foreground ink. It stays fixed across frames.".into())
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

impl<E> Plate<E> {
    /// The films of a drawing from the back to the front, and the dried paint of the board.
    fn films(&self, drawing: &Drawing<E>, paint: &PaintGpu) -> (Vec<Laid>, Option<Ground>) {
        let (coats, wet, ground) = match &drawing.parked {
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
        let offset = self.place_of(drawing);
        let dried = coats.iter().flat_map(|coats| coats.dried.iter().cloned());
        let films = dried.chain(wet).map(|film| (film, offset)).collect();
        (films, ground)
    }
}

impl<E: PerPlate> Plates<E> {
    /// False for an ordinary painting without glass or a camera.
    pub fn in_use(&self) -> bool {
        self.list.len() > 1 || !self.list[0].visible || !self.camera.is_empty()
    }

    pub fn on_glass(&self) -> bool {
        self.active > 0
    }

    pub fn check_event(&self, event: &RecordedEvent) -> Result<(), String> {
        check_event(event, self.in_use(), self.on_glass())
    }

    fn on_easel(&self) -> &Drawing<E> {
        &self.list[self.active].drawings[self.current]
    }

    /// How far the drawing on the easel slid.
    pub fn offset(&self) -> [i32; 2] {
        self.list[self.active].place_of(self.on_easel())
    }

    pub fn active_is_visible(&self) -> bool {
        self.list[self.active].visible
    }

    pub fn active_id(&self) -> &str {
        &self.list[self.active].id
    }

    /// The palette that the recording of the plate on the easel starts with.
    pub fn start(&self) -> Option<Arc<Desk>> {
        self.on_easel().start.clone()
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
                distance: plate.distance,
            })
    }

    fn parked(&self) -> impl Iterator<Item = &Parked<E>> {
        self.list
            .iter()
            .flat_map(|plate| &plate.drawings)
            .filter_map(|drawing| drawing.parked.as_ref())
    }

    /// What the session keeps for each drawing that is not on the easel, those that can be
    /// restored included.
    pub fn extras(&self) -> impl Iterator<Item = &E> {
        let removed = match &self.removed {
            Some(Removed::Plate(_, plate)) => &plate.drawings[..],
            Some(Removed::Drawing(_, _, drawing)) => std::slice::from_ref(drawing),
            None => &[],
        };
        let removed = removed.iter().filter_map(|drawing| drawing.parked.as_ref());
        self.parked().chain(removed).map(|parked| &parked.extra)
    }

    /// The same, with the drawings that were set aside longest ago first.
    pub fn extras_mut(&mut self) -> impl Iterator<Item = &mut E> {
        let removed = match &mut self.removed {
            Some(Removed::Plate(_, plate)) => &mut plate.drawings[..],
            Some(Removed::Drawing(_, _, drawing)) => std::slice::from_mut(drawing),
            None => &mut [],
        };
        let drawings = self.list.iter_mut().flat_map(|plate| &mut plate.drawings);
        let mut parked: Vec<_> = drawings
            .chain(removed)
            .filter_map(|drawing| drawing.parked.as_mut())
            .collect();
        parked.sort_by_key(|parked| parked.turn);
        parked.into_iter().map(|parked| &mut parked.extra)
    }

    /// The recordings of the drawings that are not on the easel.
    pub fn parked_recordings(&self) -> impl Iterator<Item = &Recording> {
        self.parked().map(|parked| &parked.recording)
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
        let mut easel = easel;
        let in_full = matches!(request, PlateRequest::List);
        match request {
            PlateRequest::List => {}
            PlateRequest::Add { name, above } => self.add(name, above, &mut easel)?,
            PlateRequest::Select { plate } => {
                let index = self.find(&plate)?;
                self.list[index].visible = true;
                self.switch_plate(index, &mut easel);
            }
            PlateRequest::Change { plate, change } => self.change(&plate, change)?,
            PlateRequest::Delete { plate } => {
                let index = self.find(&plate)?;
                if index == 0 {
                    return Err("The board can't be deleted. Hide or clear it instead.".into());
                }
                if index == self.active {
                    self.switch_plate(index - 1, &mut easel);
                }
                self.removed = Some(Removed::Plate(index, self.list.remove(index)));
                self.active -= usize::from(self.active > index);
            }
            PlateRequest::Restore => self.restore(&mut easel)?,
            PlateRequest::AddDrawing {
                plate,
                copy_of,
                position,
                hold,
            } => self.add_drawing(plate, copy_of, position, hold, &mut easel)?,
            PlateRequest::ChangeDrawing { drawing, change } => {
                self.change_drawing(&drawing, change)?
            }
            PlateRequest::DeleteDrawing { drawing } => self.delete_drawing(&drawing, &mut easel)?,
            PlateRequest::SelectFrame { frame, plate } => {
                let index = plate.map_or(Ok(self.active), |plate| self.find(&plate))?;
                self.go_to(self.check_frame(frame)?, index, &mut easel);
            }
            PlateRequest::SetSpeed { fps } => {
                if !(1..=FASTEST).contains(&fps) {
                    return Err(format!("fps has to be from 1 to {FASTEST}."));
                }
                self.fps = fps;
            }
            PlateRequest::SetCamera { keys } => {
                let dims = easel.paint.dims;
                let camera = Camera::new(keys, dims)?;
                if !camera.is_empty() {
                    check_canvas(dims, easel.recording)?;
                }
                self.camera = camera;
            }
            PlateRequest::AddInBetweens(_) => {
                return Err("In-betweens can't be added here.".into());
            }
        }
        self.follow_easel();
        self.stale = true;
        Ok(self.describe(easel.recording, in_full, easel.paint.dims))
    }

    fn add(
        &mut self,
        name: Option<String>,
        above: Option<String>,
        easel: &mut Easel<'_, E>,
    ) -> Result<(), String> {
        if self.list.len() >= MOST_PLATES {
            return Err(format!("A painting has at most {MOST_PLATES} plates."));
        }
        if self.list.len() == 1 {
            check_canvas(easel.paint.dims, easel.recording)?;
        }
        let below = match above {
            Some(id) => self.find(&id)?,
            None => self.active,
        };
        let removed = match &self.removed {
            Some(Removed::Plate(_, plate)) => Some(&plate.id),
            _ => None,
        };
        let mut number = self.named + 1;
        while (self.list.iter().map(|plate| &plate.id))
            .chain(removed)
            .any(|id| *id == format!("plate-{number}"))
        {
            number += 1;
        }
        self.named = number;
        let name = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| format!("Plate {number}"));
        self.park(easel);
        let mut drawing = self.empty_drawing(easel);
        drawing.offset = [0, 0];
        drawing.hold = 1;
        let plate = Plate {
            id: format!("plate-{number}"),
            name,
            visible: true,
            offset: [0, 0],
            distance: 1.,
            drawings: vec![drawing],
        };
        self.list.insert(below + 1, plate);
        self.load(below + 1, 0, easel);
        Ok(())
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
        let distance = change.distance.map(camera::check_distance).transpose()?;
        if index == 0 && distance.is_some_and(|distance| distance < 1.) {
            return Err("The board needs a distance of 1 or more, so it fills the picture.".into());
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
        plate.distance = distance.unwrap_or(plate.distance);
        if let Some(above) = above {
            let active = self.active_id().to_owned();
            let plate = self.list.remove(index);
            self.list.insert(above + usize::from(above < index), plate);
            self.active = self.find(&active)?;
        }
        Ok(())
    }

    /// Slides the drawing on the easel, or its plate with all drawings.
    pub fn slide(&mut self, offset: [i32; 2], all: bool) {
        if !self.on_glass() {
            return;
        }
        let before = self.offset();
        let plate = &mut self.list[self.active];
        let slid = if all || plate.drawings.len() == 1 {
            &mut plate.offset
        } else {
            &mut plate.drawings[self.current].offset
        };
        for axis in 0..2 {
            slid[axis] += offset[axis] - before[axis];
        }
        self.stale = true;
    }

    /// Puts the drawing that `plate` shows in the current frame on the easel.
    fn switch_plate(&mut self, plate: usize, easel: &mut Easel<'_, E>) {
        self.switch(plate, self.list[plate].at(self.frame), easel);
    }

    fn switch(&mut self, plate: usize, drawing: usize, easel: &mut Easel<'_, E>) {
        if self.list[plate].drawings[drawing].parked.is_some() {
            self.park(easel);
            self.load(plate, drawing, easel);
        }
    }

    /// Sets the drawing on the easel aside. Load one right after this.
    fn park(&mut self, easel: &mut Easel<'_, E>) {
        let paint = &mut *easel.paint;
        let mut encoder = easel.device.create_command_encoder(&Default::default());
        let changes = paint.take_changes();
        let loaded = self.loaded.take();
        let coats = paint.coats().cloned();
        let (mut wet, mut ground, mut palette) = (None, None, None);
        if let Some(loaded) = loaded {
            palette = (!changes.palette).then(|| loaded.desk.palette.clone());
            if !changes.canvas {
                (wet, ground) = (loaded.wet, loaded.ground);
            }
        }
        let whole = paint.dims.canvas_bounds();
        let painted = coats.as_ref().map_or(Some(whole), |coats| coats.painted);
        if wet.is_none() {
            wet = painted.map(|part| Arc::new(paint.film(&mut encoder, part)));
        }
        if coats.is_none() && ground.is_none() {
            ground = Some(paint.keep_ground(&mut encoder));
        }
        let desk = Arc::new(paint.keep_desk(&mut encoder, palette));
        easel.queue.submit([encoder.finish()]);

        // The light belongs to the whole painting.
        let blank = Recording {
            lighting: easel.recording.lighting.clone(),
            ..Default::default()
        };
        let next = easel.extra.for_new_plate();
        self.turn += 1;
        let parked = Parked {
            coats,
            wet,
            ground,
            desk,
            history: paint.take_history(),
            recording: std::mem::replace(easel.recording, blank),
            extra: std::mem::replace(easel.extra, next),
            turn: self.turn,
        };
        self.list[self.active].drawings[self.current].parked = Some(parked);
        self.forget_old_undo();
    }

    /// Undo steps are large, so only the drawings set aside last keep theirs.
    fn forget_old_undo(&mut self) {
        let mut parked: Vec<_> = self
            .list
            .iter_mut()
            .flat_map(|plate| &mut plate.drawings)
            .filter_map(|drawing| drawing.parked.as_mut())
            .collect();
        parked.sort_by_key(|parked| std::cmp::Reverse(parked.turn));
        // In-betweens have no steps and don't push others out.
        parked.retain(|parked| parked.history.bytes() > 0);
        let mut bytes = 0;
        for (index, parked) in parked.into_iter().enumerate() {
            bytes += parked.history.bytes();
            // The last one can always be undone after coming back.
            if index > 0 && (index >= MOST_UNDOABLE || bytes > MOST_UNDO_BYTES) {
                bytes -= parked.history.bytes();
                parked.history = UndoHistory::default();
                parked.extra.forget_undo();
            }
        }
    }

    /// Puts a drawing on the empty easel.
    fn load(&mut self, plate: usize, drawing: usize, easel: &mut Easel<'_, E>) {
        let next = self.list[plate].drawings[drawing]
            .parked
            .take()
            .expect("the easel is empty");
        let paint = &mut *easel.paint;
        let whole = paint.dims.canvas_bounds();
        self.loaded = Some(Loaded {
            wet: next.wet.clone(),
            ground: next.ground.clone(),
            desk: next.desk.clone(),
        });
        let mut commands = vec![Command::ClearPart(whole)];
        commands.extend(next.ground.map(|ground| Command::LayGround(ground, whole)));
        for film in next.coats.iter().flat_map(|coats| &coats.dried) {
            commands.push(Command::LayFilm(film.clone(), [0, 0], whole));
            commands.push(Command::DryPart(whole));
        }
        commands.extend(next.wet.map(|wet| Command::LayFilm(wet, [0, 0], whole)));
        commands.push(Command::LoadDesk(next.desk));
        commands.push(Command::SetCoats(next.coats));
        for commands in commands.chunks(STEP_COMMANDS) {
            let mut encoder = easel.device.create_command_encoder(&Default::default());
            paint.encode(easel.device, easel.queue, &mut encoder, commands);
            easel.queue.submit([encoder.finish()]);
        }
        paint.put_history(next.history);
        paint.take_changes();

        let lighting = easel.recording.lighting.take();
        *easel.recording = next.recording;
        easel.recording.lighting = lighting;
        *easel.extra = next.extra;
        self.active = plate;
        self.current = drawing;
        self.stale = true;
    }

    /// The commands that return the easel to where the recording of a glass plate starts.
    /// `None` for the board.
    pub fn rewind(&self, dims: CanvasDims) -> Option<[Command; 3]> {
        let start = self.start()?;
        Some([
            Command::ClearPart(dims.canvas_bounds()),
            Command::LoadDesk(start),
            Command::SetCoats(Some(Coats::default())),
        ])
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
            self.onion = None;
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
            touched.and_then(|touched| match self.seen_from(dims) {
                Some(_) => Some(dims.canvas_bounds()),
                None => moved(touched, self.offset(), dims),
            })
        };
        let pose = self.seen_from(dims);
        if let Some(part) = part {
            self.dress(&mut view, paint);
            let commands = if let Some(pose) = pose {
                let lens = (self.lens).get_or_insert_with(|| Arc::new(Lens::new(device)));
                let lens = lens.clone();
                self.show_through(paint, pose, &lens)
            } else {
                view.copy_sketch(encoder, paint, part);
                self.show(paint, part)
            };
            // Even the first film can show through a deep stack. Submit each
            // full step before reusing its uniforms, including any paint already
            // in the caller's encoder. Leave the last step for the caller.
            let mut rest = &commands[..];
            while rest.len() > STEP_COMMANDS {
                let (step, after) = rest.split_at(STEP_COMMANDS);
                view.encode(device, queue, encoder, step);
                let next = device.create_command_encoder(&Default::default());
                let previous = std::mem::replace(encoder, next);
                queue.submit([previous.finish()]);
                rest = after;
            }
            view.encode(device, queue, encoder, rest);
        }
        self.view = Some(view);
        self.trace_onion(device, encoder, paint, part, self.stale);
        self.stale = false;
        is_new
    }

    fn show(&self, paint: &PaintGpu, part: [u32; 4]) -> Vec<Command> {
        let mut board = None;
        let mut films: Vec<Laid> = Vec::new();
        let frame = self.peek.unwrap_or(self.frame);
        for plate in self.list.iter().filter(|plate| plate.visible) {
            let (coats, ground) = plate.films(&plate.drawings[plate.at(frame)], paint);
            board = board.or(ground);
            films.extend(coats);
        }
        stack(part, paint.dims, board, films)
    }

    /// Lays all visible plates over each other as the camera sees them.
    fn show_through(&self, paint: &PaintGpu, pose: Pose, lens: &Arc<Lens>) -> Vec<Command> {
        let dims = paint.dims;
        let whole = dims.canvas_bounds();
        let frame = self.shown_frame();
        let mut commands = vec![Command::ClearPart(whole)];
        let mut films = Vec::new();
        for (index, plate) in self.list.iter().enumerate() {
            let place = pose.place(plate.distance, dims);
            let Some(place) = place else { continue };
            let through = |sheet, part| Command::LayThrough(lens.clone(), sheet, place, part);
            if index == 0 {
                commands.push(through(Sheet::Sketch(paint.sketch().clone()), whole));
            }
            if !plate.visible {
                continue;
            }
            let (coats, ground) = plate.films(&plate.drawings[plate.at(frame)], paint);
            commands.extend(ground.map(|ground| through(Sheet::Ground(ground), whole)));
            for (film, offset) in coats {
                let [left, top, width, height] = film.bounds().map(|value| value as i32);
                let bounds = [left + offset[0], top + offset[1], width, height];
                let is_board = index == 0;
                let part = if is_board {
                    Some(whole)
                } else {
                    place.shown(bounds, dims)
                };
                if let Some(part) = part {
                    let sheet = Sheet::Film {
                        film,
                        offset,
                        is_board,
                    };
                    films.push((through(sheet, part), part));
                }
            }
        }
        let mut below = None;
        for (film, part) in films {
            commands.extend(below.map(Command::DryPart));
            commands.push(film);
            below = Some(part);
        }
        commands
    }

    /// What the camera sees in the shown frame. `None` shows the plates as they were painted.
    fn seen_from(&self, dims: CanvasDims) -> Option<Pose> {
        let camera = self.through.then_some(&self.camera)?;
        let pose = camera.pose(self.shown_frame(), self.fps, dims)?;
        (!pose.is_still()).then_some(pose)
    }

    fn shows_camera(&self) -> bool {
        self.through && !self.camera.is_empty()
    }

    /// Looks through the camera, or at the plates as they were painted. Returns what it was
    /// before.
    pub fn look_through(&mut self, camera: bool) -> bool {
        self.stale |= self.through != camera && !self.camera.is_empty();
        std::mem::replace(&mut self.through, camera)
    }

    /// Fails if a capture can't show what it asks for.
    pub fn check_look(&self, onion: bool, camera: bool) -> Result<(), String> {
        match (onion, camera) {
            (true, true) => Err("Onion skins don't show through the camera. Leave one out.".into()),
            (_, true) if self.camera.is_empty() => {
                Err("The film has no camera yet. Add one with set_camera.".into())
            }
            _ => Ok(()),
        }
    }

    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    /// For a painting that has glass plates. Others need [`PlateRequest::SetCamera`].
    pub fn put_camera(&mut self, camera: Camera) {
        self.camera = camera;
        self.stale = true;
        self.follow_easel();
    }

    fn dress(&self, view: &mut PaintGpu, paint: &PaintGpu) {
        view.look_like(paint);
        // The reference stays with the painting and not with the camera.
        view.layers.reference_visible &= !self.shows_camera();
    }

    /// The canvas to look at: the stack, or the painting itself without plates.
    ///
    /// Call [`Plates::refresh`] first.
    pub fn shown<'a>(&'a mut self, paint: &'a mut PaintGpu) -> &'a mut PaintGpu {
        let Some(mut view) = self.view.take() else {
            return paint;
        };
        self.dress(&mut view, paint);
        self.view.insert(view)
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
}

#[cfg(test)]
pub fn stack_films(dims: CanvasDims, films: Vec<(Arc<Film>, [i32; 2])>) -> Vec<Command> {
    stack(dims.canvas_bounds(), dims, None, films)
}

// Temporarily park the user's restoration slot while streaming scratch drawings.
impl<E: PerPlate> Plates<E> {
    pub(crate) fn stream_guard(&mut self) -> impl FnOnce(&mut Self) {
        let removed = self.removed.take();
        let drawn = self.drawn;
        move |plates| {
            plates.removed = removed;
            plates.drawn = drawn;
            plates.stale = true;
        }
    }
    pub(crate) fn release_scratch(&mut self) {
        self.removed = None;
    }
}
