//! The film: the drawings of each plate one after another, and the frame to work on.
//!
//! Every plate repeats its drawings until the longest plate ends, so a swimming fish needs
//! only one stroke of its tail.

use super::{Drawing, Easel, Parked, PerPlate, Plate, PlateRequest, Plates, Removed};
use crate::{
    camera::Pose,
    gpu::{CanvasDims, Coats, Desk, UndoHistory},
    in_betweens::{self, Key, Plan},
    recording::{RecordedEvent, Recording},
};
use serde_json::{json, Value};
use std::{collections::HashSet, sync::Arc};

pub const USUAL_FPS: u32 = 12;
pub const FASTEST: u32 = 60;
const LONGEST_HOLD: u32 = 600;
const MOST_DRAWINGS: usize = 600;
/// Kept paint above this could push the painting itself out of graphics memory.
const MOST_KEPT_BYTES: u64 = 3 << 30;

#[derive(Clone, Debug, Default)]
pub struct DrawingChange {
    pub hold: Option<u32>,
    pub offset: Option<[i32; 2]>,
    /// The new place among the drawings of its plate, counted from 1.
    pub position: Option<usize>,
}

/// The drawings of a plate as a list shows them.
pub struct Strip<'a> {
    pub plate: &'a str,
    pub name: &'a str,
    pub active: bool,
    /// The id and hold of each drawing.
    pub drawings: Vec<(&'a str, u32)>,
}

impl<E> Plate<E> {
    /// The number of frames before the drawings repeat.
    pub(super) fn length(&self) -> u32 {
        self.drawings.iter().map(|drawing| drawing.hold).sum()
    }

    /// The drawing that a frame shows.
    pub(super) fn at(&self, frame: u32) -> usize {
        let mut left = frame % self.length();
        for (index, drawing) in self.drawings.iter().enumerate() {
            if left < drawing.hold {
                return index;
            }
            left -= drawing.hold;
        }
        0
    }

    fn first_frame(&self, drawing: usize) -> u32 {
        let before = &self.drawings[..drawing];
        before.iter().map(|drawing| drawing.hold).sum()
    }

    /// How far a drawing slid from where it was painted.
    pub(super) fn place_of(&self, drawing: &Drawing<E>) -> [i32; 2] {
        [0, 1].map(|axis| self.offset[axis] + drawing.offset[axis])
    }
}

pub(super) fn check_hold(hold: u32) -> Result<u32, String> {
    if (1..=LONGEST_HOLD).contains(&hold) {
        Ok(hold)
    } else {
        Err(format!("hold has to be from 1 to {LONGEST_HOLD} frames."))
    }
}

fn check_position(position: Option<usize>, most: usize) -> Result<(), String> {
    match position {
        Some(position) if !(1..=most).contains(&position) => {
            Err(format!("position has to be from 1 to {most}."))
        }
        _ => Ok(()),
    }
}

impl<E: PerPlate> Plates<E> {
    /// The number of frames in the film. The board has one.
    pub fn frames(&self) -> u32 {
        let plates = self.list.iter().map(Plate::length).max().unwrap_or(1);
        plates.max(self.camera.length())
    }

    /// The frame to work on, counted from 0.
    pub fn frame(&self) -> u32 {
        self.frame
    }

    pub fn fps(&self) -> u32 {
        self.fps
    }

    pub fn drawing_id(&self) -> &str {
        &self.on_easel().id
    }

    pub fn hold(&self) -> u32 {
        self.on_easel().hold
    }

    /// The place of the drawing on the easel among those of its plate, counted from 1, and
    /// how many there are.
    pub fn position(&self) -> (usize, usize) {
        (self.current + 1, self.list[self.active].drawings.len())
    }

    /// The glass plates with their drawings, from the back to the front.
    pub fn strips(&self) -> impl DoubleEndedIterator<Item = Strip<'_>> + ExactSizeIterator {
        let glass = self.list.iter().enumerate().skip(1);
        glass.map(|(index, plate)| Strip {
            plate: &plate.id,
            name: &plate.name,
            active: index == self.active,
            drawings: (plate.drawings.iter())
                .map(|drawing| (drawing.id.as_str(), drawing.hold))
                .collect(),
        })
    }

    /// The drawings that a frame of the film shows, and where the camera is. Frames with the
    /// same ones look the same.
    pub fn picture(&self, frame: u32, dims: CanvasDims) -> (Vec<usize>, Option<Pose>) {
        let visible = self.list.iter().filter(|plate| plate.visible);
        let drawings = visible.map(|plate| plate.at(frame)).collect();
        (drawings, self.camera.pose(frame, self.fps, dims))
    }

    /// Turns a frame counted from 1 into one counted from 0.
    pub fn check_frame(&self, frame: u32) -> Result<u32, String> {
        let frames = self.frames();
        if (1..=frames).contains(&frame) {
            Ok(frame - 1)
        } else {
            Err(format!("The film has frames 1 to {frames}."))
        }
    }

    /// The frame that shows, counted from 0.
    pub fn shown_frame(&self) -> u32 {
        self.peek.unwrap_or(self.frame)
    }

    /// Looks at another frame, counted from 0, without changing the easel. `None` returns to
    /// the frame to work on. Returns what it was before.
    pub fn peek(&mut self, frame: Option<u32>) -> Option<u32> {
        self.stale |= self.peek != frame;
        std::mem::replace(&mut self.peek, frame)
    }

    /// Stays on the drawing on the easel when the film around it changed.
    pub(super) fn follow_easel(&mut self) {
        let plate = &self.list[self.active];
        if self.frame >= self.frames() || plate.at(self.frame) != self.current {
            self.frame = plate.first_frame(self.current);
        }
    }

    pub(super) fn describe(&self, recording: &Recording, in_full: bool, dims: CanvasDims) -> Value {
        let strokes = |drawing: &Drawing<E>| {
            let painted = |event: &&RecordedEvent| {
                matches!(event, RecordedEvent::Stroke { samples, .. }
                    | RecordedEvent::Splatter { samples, .. } if !samples.is_empty())
            };
            let parked = drawing.parked.as_ref();
            let recording = parked.map_or(recording, |parked| &parked.recording);
            recording.events.iter().filter(painted).count()
        };
        let drawing = |plate: &Plate<E>, index: usize| {
            let drawing = &plate.drawings[index];
            json!({
                "id": drawing.id, "first_frame": plate.first_frame(index) + 1,
                "hold": drawing.hold, "offset": drawing.offset, "strokes": strokes(drawing),
            })
        };
        let plates: Vec<_> = self
            .list
            .iter()
            .enumerate()
            .map(|(index, plate)| {
                let mut shown = json!({
                    "id": plate.id, "name": plate.name, "visible": plate.visible,
                    "offset": plate.offset, "distance": plate.distance,
                    "strokes": strokes(&plate.drawings[plate.at(self.frame)]),
                });
                if index > 0 {
                    shown["drawing_count"] = plate.drawings.len().into();
                    if in_full {
                        let all = 0..plate.drawings.len();
                        shown["drawings"] = all.map(|index| drawing(plate, index)).collect();
                    }
                }
                shown
            })
            .collect();
        let mut reply = json!({
            "active": self.active_id(), "frame": self.frame + 1, "frames": self.frames(),
            "fps": self.fps, "back_to_front": plates,
        });
        if in_full {
            reply["drawing_memory"] = self.memory();
        }
        if !self.camera.is_empty() {
            let board = self.list[0].distance;
            reply["camera"] = (self.camera).describe(self.frames(), self.fps, dims, board);
        }
        if self.on_glass() {
            reply["drawing"] = drawing(&self.list[self.active], self.current);
        }
        reply
    }

    fn find_drawing(&self, id: &str) -> Result<(usize, usize), String> {
        let glass = self.list.iter().enumerate().skip(1);
        glass
            .filter_map(|(plate, drawings)| {
                let drawings = &drawings.drawings;
                Some((plate, drawings.iter().position(|drawing| drawing.id == id)?))
            })
            .next()
            .ok_or_else(|| format!("There is no drawing '{id}'. plates lists all drawings."))
    }

    pub(super) fn go_to(&mut self, frame: u32, plate: usize, easel: &mut Easel<'_, E>) {
        self.frame = frame;
        self.switch_plate(plate, easel);
    }

    /// The request that returns to a drawing of `plate`. The board has only `frame`, counted
    /// from 1.
    pub fn way_back(&self, drawing: &str, frame: u32, plate: String) -> PlateRequest {
        let frame = match self.find_drawing(drawing) {
            Ok((plate, place)) => self.list[plate].first_frame(place) + 1,
            Err(_) => frame.min(self.frames()),
        };
        let plate = Some(plate);
        PlateRequest::SelectFrame { frame, plate }
    }

    /// Works out the drawings between two poses. `recording` belongs to the easel.
    pub fn plan_in_betweens(
        &self,
        request: &in_betweens::Request,
        recording: &Recording,
    ) -> Result<Plan, String> {
        self.plan_sample(request, recording, None)
    }
    pub(crate) fn plan_sample(
        &self,
        request: &in_betweens::Request,
        recording: &Recording,
        only: Option<u32>,
    ) -> Result<Plan, String> {
        let from = request.from.as_deref().unwrap_or(self.drawing_id());
        let (plate, from) = self
            .find_drawing(from)
            .map_err(|message| match request.from {
                Some(_) => message,
                None => {
                    "The board stays the same in the whole film. Select a glass plate first.".into()
                }
            })?;
        let drawings = &self.list[plate].drawings;
        let to = match &request.to {
            Some(to) => match self.find_drawing(to)? {
                (other, to) if other == plate => to,
                _ => return Err("Both drawings have to be on the same plate.".into()),
            },
            None => (from + 1) % drawings.len(),
        };
        if from == to {
            return Err("In-betweens need two different drawings on the plate.".into());
        }
        request.hold.map(check_hold).transpose()?;
        let key = |place: usize| {
            let drawing = &drawings[place];
            let parked = drawing.parked.as_ref();
            Key {
                id: &drawing.id,
                offset: drawing.offset,
                events: &parked.map_or(recording, |parked| &parked.recording).events,
            }
        };
        match only {
            None => Plan::new(request, &self.list[plate].id, from + 2, key(from), key(to)),
            Some(n) => Plan::sample(
                request,
                &self.list[plate].id,
                from + 2,
                key(from),
                key(to),
                Some(n),
            ),
        }
    }

    fn new_drawing_id(&mut self) -> String {
        let mut taken: HashSet<&str> = self
            .list
            .iter()
            .flat_map(|plate| &plate.drawings)
            .map(|drawing| drawing.id.as_str())
            .collect();
        match &self.removed {
            Some(Removed::Drawing(_, _, drawing)) => drop(taken.insert(&drawing.id)),
            Some(Removed::Plate(_, plate)) => {
                taken.extend(plate.drawings.iter().map(|drawing| drawing.id.as_str()))
            }
            None => {}
        }
        let mut number = self.drawn + 1;
        while taken.contains(format!("drawing-{number}").as_str()) {
            number += 1;
        }
        self.drawn = number;
        format!("drawing-{number}")
    }

    fn just_parked(&self) -> &Parked<E> {
        let parked = self.on_easel().parked.as_ref();
        parked.expect("call this between park and load")
    }

    /// An empty drawing with the palette of the one that was just set aside.
    pub(super) fn empty_drawing(&mut self, easel: &Easel<'_, E>) -> Drawing<E> {
        let id = self.new_drawing_id();
        let before = self.just_parked();
        let start = Arc::new(Desk {
            palette: before.desk.palette.clone(),
            state: easel.paint.clean_brushes(),
        });
        let dims = easel.paint.dims;
        Drawing {
            id,
            hold: self.on_easel().hold,
            offset: self.on_easel().offset,
            start: Some(start.clone()),
            parked: Some(Parked {
                coats: Some(Coats::default()),
                wet: None,
                ground: None,
                desk: start,
                history: UndoHistory::default(),
                recording: Recording {
                    canvas_width: Some(dims.width),
                    canvas_height: Some(dims.height),
                    tile: Some(easel.paint.tile),
                    ..Default::default()
                },
                extra: before.extra.for_new_plate(),
                turn: 0,
            }),
        }
    }

    /// A copy that shares its paint with the original, which must not be on the easel.
    fn copy(&mut self, plate: usize, drawing: usize) -> Drawing<E> {
        let id = self.new_drawing_id();
        let original = &self.list[plate].drawings[drawing];
        let parked = original.parked.as_ref().expect("the easel is empty");
        Drawing {
            id,
            hold: original.hold,
            offset: original.offset,
            start: original.start.clone(),
            parked: Some(Parked {
                coats: parked.coats.clone(),
                wet: parked.wet.clone(),
                ground: None,
                desk: parked.desk.clone(),
                history: UndoHistory::default(),
                recording: parked.recording.clone(),
                extra: parked.extra.for_copy(),
                turn: 0,
            }),
        }
    }

    pub(super) fn add_drawing(
        &mut self,
        plate: Option<String>,
        copy_of: Option<String>,
        position: Option<usize>,
        hold: Option<u32>,
        easel: &mut Easel<'_, E>,
    ) -> Result<(), String> {
        let original = copy_of.map(|id| self.find_drawing(&id)).transpose()?;
        let plate = match (plate, original) {
            (Some(plate), _) => self.find(&plate)?,
            (None, Some((plate, _))) => plate,
            (None, None) => self.active,
        };
        if plate == 0 {
            return Err(
                "The board stays the same in the whole film. Select a glass plate first.".into(),
            );
        }
        let hold = hold.map(check_hold).transpose()?;
        check_position(position, self.list[plate].drawings.len() + 1)?;
        self.check_drawing_capacity()?;
        // An empty drawing continues with the palette of the one before it.
        self.switch_plate(plate, easel);
        self.park(easel);
        let mut drawing = match original {
            Some((plate, drawing)) => self.copy(plate, drawing),
            None => self.empty_drawing(easel),
        };
        drawing.hold = hold.unwrap_or(drawing.hold);
        let place = position.map_or(self.current + 1, |position| position - 1);
        self.list[plate].drawings.insert(place, drawing);
        self.load(plate, place, easel);
        self.frame = self.list[plate].first_frame(place);
        Ok(())
    }

    pub(super) fn change_drawing(&mut self, id: &str, change: DrawingChange) -> Result<(), String> {
        let (plate, place) = self.find_drawing(id)?;
        let hold = change.hold.map(check_hold).transpose()?;
        let drawings = &mut self.list[plate].drawings;
        check_position(change.position, drawings.len())?;
        let drawing = &mut drawings[place];
        drawing.hold = hold.unwrap_or(drawing.hold);
        drawing.offset = change.offset.unwrap_or(drawing.offset);
        if let Some(position) = change.position {
            let on_easel = self.drawing_id().to_owned();
            let drawings = &mut self.list[plate].drawings;
            let drawing = drawings.remove(place);
            drawings.insert(position - 1, drawing);
            if plate == self.active {
                (_, self.current) = self.find_drawing(&on_easel)?;
            }
        }
        Ok(())
    }

    pub(super) fn delete_drawing(
        &mut self,
        id: &str,
        easel: &mut Easel<'_, E>,
    ) -> Result<(), String> {
        let (plate, place) = self.find_drawing(id)?;
        if self.list[plate].drawings.len() == 1 {
            return Err("A plate needs at least one drawing. Delete the plate instead.".into());
        }
        if (plate, place) == (self.active, self.current) {
            let next = if place > 0 { place - 1 } else { 1 };
            self.switch(plate, next, easel);
        }
        let drawing = self.list[plate].drawings.remove(place);
        if plate == self.active && self.current > place {
            self.current -= 1;
        }
        let plate = self.list[plate].id.clone();
        self.removed = Some(Removed::Drawing(plate, place, drawing));
        Ok(())
    }

    pub(super) fn restore(&mut self, easel: &mut Easel<'_, E>) -> Result<(), String> {
        match self.removed.take() {
            None => return Err("Nothing was deleted that can come back.".into()),
            Some(Removed::Plate(index, plate)) => {
                let index = index.min(self.list.len());
                self.list.insert(index, plate);
                self.active += usize::from(self.active >= index);
            }
            Some(Removed::Drawing(plate, place, drawing)) => {
                let plate = self.find(&plate)?;
                let place = place.min(self.list[plate].drawings.len());
                self.list[plate].drawings.insert(place, drawing);
                if plate == self.active && self.current >= place {
                    self.current += 1;
                }
                self.switch(plate, place, easel);
                self.frame = self.list[plate].first_frame(place);
            }
        }
        Ok(())
    }

    pub(crate) fn check_drawing_capacity(&self) -> Result<(), String> {
        let count: usize = self.list.iter().map(|plate| plate.drawings.len()).sum();
        if count > MOST_DRAWINGS {
            return Err(format!(
                "A painting has at most {MOST_DRAWINGS} drawings on glass."
            ));
        }
        let used = self.kept_bytes();
        if used > MOST_KEPT_BYTES {
            return Err(format!(
                "Drawing memory uses {used} bytes (limit {MOST_KEPT_BYTES}). Use a smaller canvas, longer holds or cycles instead of new drawings."
            ));
        }
        Ok(())
    }

    pub(crate) fn memory(&self) -> Value {
        let used = self.kept_bytes();
        let count: usize = self.list.iter().skip(1).map(|p| p.drawings.len()).sum();
        json!({"used_bytes":used,"limit_bytes":MOST_KEPT_BYTES,
            "remaining_bytes":MOST_KEPT_BYTES.saturating_sub(used),
            "drawings":count,"drawing_limit":MOST_DRAWINGS,
            "warning_percent":pressure(used)})
    }

    pub(crate) fn estimate(&self, dims: CanvasDims, additional: u32) -> Value {
        let memory = self.memory();
        let per = crate::gpu::Film::size(dims.canvas_bounds()) + 2 * Desk::palette_size(dims);
        let bytes = memory["used_bytes"]
            .as_u64()
            .unwrap()
            .saturating_add(per.saturating_mul(additional.into()));
        let count = memory["drawings"].as_u64().unwrap() + u64::from(additional);
        let fits = bytes <= MOST_KEPT_BYTES && count <= MOST_DRAWINGS as u64;
        json!({"drawing_memory":memory,"additional_drawings":additional,"bytes_per_drawing":per,
            "estimated_bytes":bytes,"estimated_drawings":count,"likely_to_fit":fits,
            "projected_warning_percent":pressure(bytes),
            "assumption":"One full wet canvas and two independent palettes per additional drawing. Shared copies and sparse marks may use less. Dried layers may use more.",
            "recommendation":if fits {"Check plates after edits."}else{"Use holds, cycles or preflight a streaming export."}})
    }

    /// The graphics memory of all drawings set aside, where shared paint counts once.
    fn kept_bytes(&self) -> u64 {
        let mut seen = HashSet::new();
        let mut bytes = 0;
        let mut count = |buffer: &wgpu::Buffer| {
            if seen.insert(buffer.clone()) {
                bytes += buffer.size();
            }
        };
        let drawings = self.list.iter().flat_map(|plate| &plate.drawings);
        drawings.for_each(|drawing| {
            if let Some(start) = &drawing.start {
                count(&start.palette);
            }
            if let Some(parked) = &drawing.parked {
                let dried = parked.coats.iter().flat_map(|coats| &coats.dried);
                dried
                    .chain(&parked.wet)
                    .for_each(|film| count(film.buffer()));
                count(&parked.desk.palette);
            }
        });
        bytes
    }
}

fn pressure(bytes: u64) -> Option<u64> {
    [95, 85, 70]
        .into_iter()
        .find(|&percent| bytes.saturating_mul(100) >= MOST_KEPT_BYTES * percent)
}

#[cfg(test)]
#[test]
fn drawing_warning_thresholds() {
    assert_eq!(pressure(0), None);
    for (level, previous) in [(70, None), (85, Some(70)), (95, Some(85))] {
        let start = (MOST_KEPT_BYTES * level).div_ceil(100);
        assert_eq!(pressure(start - 1), previous);
        assert_eq!(pressure(start), Some(level));
    }
    assert_eq!(pressure(MOST_KEPT_BYTES + 1), Some(95));
}
