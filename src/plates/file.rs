//! Plates and their drawings in a project file.

use super::{film, Drawing, Parked, PerPlate, Plate, Plates, MOST_PLATES};
use crate::{
    camera::{self, Camera},
    gpu::{kept_buffer, CanvasDims, Coats, Desk, Film, Ground, PaintGpu, UndoHistory, BRUSH_BYTES},
    recording::Recording,
};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::Arc};

/// The plates of a project file, from the back to the front.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlatesMeta {
    plates: Vec<PlateMeta>,
    #[serde(default = "usual_fps")]
    fps: u32,
    /// The frame to work on, counted from 0.
    #[serde(default)]
    frame: u32,
    #[serde(default)]
    camera: Camera,
    /// Which stored part each piece of paint is, because copies share theirs. Without this,
    /// every piece has its own.
    #[serde(default)]
    stored: Vec<usize>,
    /// The paint of the plates in the order of [`PlatesMeta::part_sizes`]. It lies outside
    /// of the description.
    #[serde(skip)]
    pub parts: Vec<Vec<u8>>,
}

fn usual_fps() -> u32 {
    film::USUAL_FPS
}

fn usual_distance() -> f32 {
    1.
}

fn one_frame() -> u32 {
    1
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PlateMeta {
    id: String,
    name: String,
    visible: bool,
    offset: [i32; 2],
    #[serde(default = "usual_distance")]
    distance: f32,
    #[serde(default)]
    drawings: Vec<DrawingMeta>,
    /// The only drawing of a plate, in files from before there were frames.
    #[serde(flatten, skip_serializing)]
    only: Option<DrawingMeta>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct DrawingMeta {
    #[serde(default, rename = "drawing")]
    id: String,
    #[serde(default = "one_frame")]
    hold: u32,
    #[serde(default, rename = "slid")]
    offset: [i32; 2],
    /// The bounds of the dried films.
    dried: Vec<[u32; 4]>,
    /// The bounds of the wet film.
    wet: Option<[u32; 4]>,
    /// The drawing on the easel has none, because the project holds it.
    recording: Option<Recording>,
    #[serde(default)]
    jars: Vec<bool>,
}

impl PlatesMeta {
    /// Brings a description from before there were frames up to date.
    pub fn upgrade(&mut self) {
        for (index, plate) in self.plates.iter_mut().enumerate() {
            if let Some(mut only) = plate.only.take().filter(|_| plate.drawings.is_empty()) {
                only.id = format!("drawing-{index}");
                plate.drawings.push(only);
            }
        }
    }

    /// The sizes of the parts in bytes. Fails if the description makes no sense.
    pub fn part_sizes(&self, dims: CanvasDims) -> Result<Vec<usize>, String> {
        let broken = || "Corrupt plates in .pigment file.".to_owned();
        let drawings = || self.plates.iter().flat_map(|plate| &plate.drawings);
        let on_easel = drawings().filter(|drawing| drawing.recording.is_none());
        let bare = self.plates.iter().any(|plate| plate.drawings.is_empty());
        let still = self.plates.first().map(|board| board.drawings.len()) == Some(1);
        if self.plates.len() > MOST_PLATES
            || on_easel.count() != 1
            || bare
            || !still
            || !(1..=film::FASTEST).contains(&self.fps)
            || self.camera.check(dims).is_err()
            || (self.plates.iter()).any(|plate| camera::check_distance(plate.distance).is_err())
            || drawings().any(|drawing| film::check_hold(drawing.hold).is_err())
        {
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
            for drawing in &plate.drawings {
                if index > 0 {
                    sizes.extend(desk);
                }
                for bounds in &drawing.dried {
                    sizes.push(film(bounds)?);
                }
                if drawing.recording.is_some() {
                    if let Some(bounds) = &drawing.wet {
                        sizes.push(film(bounds)?);
                    }
                    if index == 0 {
                        sizes.extend([dims.dry_bytes(), dims.substrate_bytes()]);
                    }
                    sizes.extend(desk);
                }
            }
        }
        if !self.stored.is_empty() {
            if self.stored.len() != sizes.len() {
                return Err(broken());
            }
            let mut stored = Vec::new();
            for (part, size) in self.stored.iter().zip(sizes) {
                match stored.get(*part) {
                    Some(same) if *same == size => {}
                    None if *part == stored.len() => stored.push(size),
                    _ => return Err(broken()),
                }
            }
            sizes = stored;
        }
        Ok(sizes.into_iter().map(|size| size as usize).collect())
    }
}

/// The paint that the plates hold. Each buffer is kept once.
#[derive(Default)]
struct Parts {
    known: HashMap<wgpu::Buffer, usize>,
    buffers: Vec<wgpu::Buffer>,
    stored: Vec<usize>,
}

impl Parts {
    fn push(&mut self, buffer: &wgpu::Buffer) {
        let part = *self.known.entry(buffer.clone()).or_insert_with(|| {
            self.buffers.push(buffer.clone());
            self.buffers.len() - 1
        });
        self.stored.push(part);
    }

    fn push_desk(&mut self, desk: &Desk) {
        self.push(&desk.palette);
        self.push(&desk.state);
    }
}

/// How much paint may wait for the graphics card while a project opens.
const MOST_WAITING: usize = 256 << 20;

/// Moves the parts of a project to graphics memory and frees them one by one. Returns the
/// states of the brushes as well, by their part.
fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    parts: Vec<Vec<u8>>,
) -> (Vec<wgpu::Buffer>, HashMap<usize, Vec<u8>>) {
    let mut waiting = 0;
    let mut states = HashMap::new();
    let mut buffers = Vec::with_capacity(parts.len());
    for (index, part) in parts.into_iter().enumerate() {
        buffers.push(kept_buffer(device, "Plate paint", &part));
        // wgpu keeps a copy of each part until the graphics card has it.
        waiting += part.len();
        if waiting > MOST_WAITING {
            queue.submit([]);
            let _ = device.poll(wgpu::Maintain::Wait);
            waiting = 0;
        }
        // No film or palette has this size, which is not a whole number of pixels.
        if part.len() == BRUSH_BYTES as usize {
            states.insert(index, part);
        }
    }
    (buffers, states)
}

impl<E: PerPlate> Plates<E> {
    /// Describes the plates for a project file and lists the paint that only they hold.
    /// `None` without plates.
    ///
    /// Kept paint never changes, so it can be read long after this while painting goes on.
    pub fn save(&self, paint: &PaintGpu) -> Option<(PlatesMeta, Vec<wgpu::Buffer>)> {
        if !self.in_use() {
            return None;
        }
        let mut parts = Parts::default();
        let mut plates = Vec::new();
        for plate in &self.list {
            let mut drawings = Vec::new();
            for drawing in &plate.drawings {
                let parked = drawing.parked.as_ref();
                let coats = match parked {
                    Some(parked) => parked.coats.as_ref(),
                    None => paint.coats(),
                };
                let dried = coats.map_or(&[][..], |coats| &coats.dried);
                if let Some(start) = &drawing.start {
                    parts.push_desk(start);
                }
                dried.iter().for_each(|film| parts.push(film.buffer()));
                if let Some(parked) = parked {
                    if let Some(film) = &parked.wet {
                        parts.push(film.buffer());
                    }
                    if let Some(ground) = &parked.ground {
                        parts.push(&ground.dry_canvas);
                        parts.push(&ground.dry_substrate);
                    }
                    parts.push_desk(&parked.desk);
                }
                drawings.push(DrawingMeta {
                    id: drawing.id.clone(),
                    hold: drawing.hold,
                    offset: drawing.offset,
                    dried: dried.iter().map(|film| film.bounds()).collect(),
                    wet: match parked {
                        Some(parked) => parked.wet.as_ref().map(|film| film.bounds()),
                        None => coats.and_then(|coats| coats.painted),
                    },
                    recording: parked.map(|parked| parked.recording.clone()),
                    jars: parked.map(|parked| parked.extra.jars()).unwrap_or_default(),
                });
            }
            plates.push(PlateMeta {
                id: plate.id.clone(),
                name: plate.name.clone(),
                visible: plate.visible,
                offset: plate.offset,
                distance: plate.distance,
                drawings,
                only: None,
            });
        }
        let meta = PlatesMeta {
            plates,
            fps: self.fps,
            frame: self.frame,
            camera: self.camera.clone(),
            stored: parts.stored,
            parts: Vec::new(),
        };
        Some((meta, parts.buffers))
    }

    /// Sets up the plates of a project file. Returns the coats of the drawing on the easel,
    /// for [`crate::gpu::Command::SetCoats`] after the project was loaded.
    pub fn open(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meta: PlatesMeta,
    ) -> Option<Coats> {
        let (buffers, states) = upload(device, queue, meta.parts);
        let mut stored = meta.stored.into_iter();
        let mut next = 0..;
        // Returns the number of the next part.
        let mut part = || {
            let own = next.next().unwrap_or_default();
            stored.next().unwrap_or(own)
        };
        let mut on_easel = None;
        self.list.clear();
        for (index, plate) in meta.plates.into_iter().enumerate() {
            let mut drawings = Vec::new();
            for (place, drawing) in plate.drawings.into_iter().enumerate() {
                let mut buffer = || buffers[part()].clone();
                let start = (index > 0).then(|| {
                    Arc::new(Desk {
                        palette: buffer(),
                        state: buffer(),
                    })
                });
                let dried = (drawing.dried.iter())
                    .map(|bounds| Arc::new(Film::open(*bounds, buffer())))
                    .collect();
                let coats = (index > 0).then_some(Coats {
                    dried,
                    painted: drawing.wet,
                });
                let parked = if let Some(mut recording) = drawing.recording {
                    let wet = (drawing.wet).map(|bounds| Arc::new(Film::open(bounds, buffer())));
                    let ground = (index == 0).then(|| Ground {
                        dry_canvas: buffer(),
                        dry_substrate: buffer(),
                    });
                    let (palette, state) = (part(), part());
                    let mut extra = E::open(&drawing.jars, &states[&state]);
                    extra.restored(&mut recording);
                    Some(Parked {
                        coats,
                        wet,
                        ground,
                        desk: Arc::new(Desk {
                            palette: buffers[palette].clone(),
                            state: buffers[state].clone(),
                        }),
                        history: UndoHistory::default(),
                        extra,
                        recording,
                        turn: 0,
                    })
                } else {
                    self.active = index;
                    self.current = place;
                    on_easel = coats;
                    None
                };
                drawings.push(Drawing {
                    id: drawing.id,
                    hold: drawing.hold,
                    offset: drawing.offset,
                    start,
                    parked,
                });
            }
            self.list.push(Plate {
                id: plate.id,
                name: plate.name,
                visible: plate.visible,
                offset: plate.offset,
                distance: plate.distance,
                drawings,
            });
        }
        self.fps = meta.fps;
        self.frame = meta.frame;
        self.camera = meta.camera;
        self.follow_easel();
        self.loaded = None;
        self.peek = None;
        self.removed = None;
        self.view = None;
        self.onion = None;
        self.stale = true;
        on_easel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn meta(plates: serde_json::Value) -> PlatesMeta {
        let mut meta: PlatesMeta = serde_json::from_value(plates).unwrap();
        meta.upgrade();
        meta
    }

    #[test]
    fn plates_from_before_there_were_frames_still_open() {
        let dims = CanvasDims::new(256, 192);
        let old = meta(json!({"plates": [
            {"id": "board", "name": "Board", "visible": true, "offset": [0, 0], "dried": [],
                "wet": [0, 0, 256, 192], "recording": Recording::default(), "jars": [true]},
            {"id": "plate-1", "name": "Fish", "visible": true, "offset": [7, -2],
                "dried": [[0, 0, 8, 8]], "wet": null, "recording": null},
        ]}));
        assert_eq!(old.part_sizes(dims).unwrap().len(), 8);
        let fish = &old.plates[1];
        assert_eq!((fish.offset, fish.drawings[0].offset), ([7, -2], [0, 0]));
        assert_eq!((fish.drawings[0].hold, old.fps), (1, 12));
        // What is written now reads back the same.
        let new = meta(serde_json::to_value(&old).unwrap());
        assert_eq!(new.part_sizes(dims), old.part_sizes(dims));
    }

    #[test]
    fn broken_films_are_refused() {
        let dims = CanvasDims::new(256, 192);
        let film = |hold: u32, stored: &[usize]| {
            let drawing = |recording: Option<Recording>| {
                json!({"drawing": "a", "hold": hold, "dried": [],
                "wet": null, "recording": recording})
            };
            let plate = |id: &str, drawings| {
                json!({"id": id, "name": id, "visible": true,
                "offset": [0, 0], "drawings": drawings})
            };
            let board = drawing(Some(Recording::default()));
            meta(json!({"stored": stored, "plates": [
                plate("board", json!([board])), plate("fish", json!([drawing(None)]))]}))
        };
        let count = |hold, stored: &[usize]| film(hold, stored).part_sizes(dims).map(|s| s.len());
        assert_eq!(count(2, &[]), Ok(6));
        assert_eq!(count(2, &[0, 1, 2, 3, 2, 3]), Ok(4));
        assert!(count(0, &[]).is_err());
        for stored in [
            &[0, 1, 2, 3, 2][..],
            &[0, 1, 2, 3, 3, 2],
            &[0, 1, 2, 3, 9, 4],
        ] {
            assert!(count(1, stored).is_err());
        }
    }
}
