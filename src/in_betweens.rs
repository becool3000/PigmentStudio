//! In-betweens: drawings that lead from one pose to the next.
//!
//! A pose starts as a copy of another drawing, so both have the same strokes. Each
//! in-between is a copy of the nearer pose whose strokes are moved part of the way and
//! painted again. Parts turn around their joint like real ones. A straight line from pose to
//! pose would shrink them on the way.

use crate::{
    plates::{DrawingChange, PlateRequest},
    recording::{RecordedEvent, RecordedSample, SurfaceKind},
    stroke_move::{between, Moved, StrokeMover},
};
use egui::{emath::Rot2, Pos2, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    f32::consts::PI,
};

pub const MOST: u32 = 60;
/// Strokes that a turn and a move explain up to this many pixels belong together.
const STIFF: f32 = 0.75;
/// A part turns around a point up to this many times its own size away. Farther ones mean
/// that it travels.
const REACH: f32 = 3.;

/// How the speed changes on the way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    /// Starts and ends slowly.
    #[default]
    Both,
    SpeedUp,
    SlowDown,
    Even,
}

impl Ease {
    pub fn at(self, share: f32) -> f32 {
        match self {
            Self::Both => share * share * (3. - 2. * share),
            Self::SpeedUp => share * share,
            Self::SlowDown => share * (2. - share),
            Self::Even => share,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    /// The drawing on the easel otherwise.
    pub from: Option<String>,
    /// The next drawing of the plate otherwise. After the last one comes the first.
    pub to: Option<String>,
    pub count: u32,
    pub ease: Ease,
    pub hold: Option<u32>,
}

/// A drawing on its way.
#[derive(Clone, Copy)]
pub struct Key<'a> {
    pub id: &'a str,
    pub offset: [i32; 2],
    pub events: &'a [RecordedEvent],
}

struct Pose {
    copy_of: String,
    offset: [i32; 2],
    changes: Vec<(usize, RecordedEvent)>,
}

/// In-betweens that wait to be painted.
pub struct Plan {
    plate: String,
    /// The place of the first one, counted from 1.
    position: usize,
    hold: u32,
    poses: Vec<Pose>,
    /// Strokes that only one of the poses has.
    pub unmatched: usize,
}

impl Plan {
    pub fn new(
        request: &Request,
        plate: &str,
        position: usize,
        from: Key<'_>,
        to: Key<'_>,
    ) -> Result<Self, String> {
        Self::sample(request, plate, position, from, to, None)
    }
    pub(crate) fn sample(
        request: &Request,
        plate: &str,
        position: usize,
        from: Key<'_>,
        to: Key<'_>,
        only: Option<u32>,
    ) -> Result<Self, String> {
        if !(1..=MOST).contains(&request.count) {
            return Err(format!("count has to be from 1 to {MOST}."));
        }
        let ways = Ways::new(from.events, to.events);
        // Only interpolate loads with a matching next stroke in the same event slot.
        let mut colors = Vec::new();
        if ways.unmatched == 0 && ways.same + ways.strokes.len() > 0 {
            for (index, (a, b)) in from.events.iter().zip(to.events).enumerate() {
                if let (
                    RecordedEvent::SetMix {
                        recipe: left,
                        brush: x,
                        clean: c,
                        legacy_reservoir: u,
                        ..
                    },
                    RecordedEvent::SetMix {
                        recipe: right,
                        brush: y,
                        clean: d,
                        legacy_reservoir: v,
                        ..
                    },
                ) = (a, b)
                {
                    if (x, c, u) == (y, d, v) && left != right {
                        let uses_brush = |e: &RecordedEvent| matches!(e,RecordedEvent::Stroke{brush,..} | RecordedEvent::SetMix{brush,..} if brush==x);
                        let related = from.events[index + 1..]
                            .iter()
                            .zip(&to.events[index + 1..])
                            .find(|(a, b)| uses_brush(a) || uses_brush(b));
                        if related.is_some_and(|(a, b)| {
                            matches!(a, RecordedEvent::Stroke { .. }) && same_stroke(a, b)
                        }) {
                            colors.push((index, *left, *right));
                        }
                    }
                }
            }
        }
        if ways.strokes.is_empty() && colors.is_empty() && from.offset == to.offset {
            return Err(if ways.same == 0 {
                "These drawings have no strokes in common. Make the second pose from a copy of \
                 the first."
            } else {
                "Nothing moves between these drawings. Move strokes of the second one, or slide \
                 it, first."
            }
            .into());
        }
        let poses = (only.unwrap_or(1)..=only.unwrap_or(request.count))
            .map(|number| {
                let share = (request.ease).at(number as f32 / (request.count + 1) as f32);
                let nearer = if share < 0.5 { from } else { to };
                Pose {
                    copy_of: nearer.id.into(),
                    offset: [0, 1].map(|axis| {
                        let (a, b) = (from.offset[axis] as f32, to.offset[axis] as f32);
                        (a + (b - a) * share).round() as i32
                    }),
                    changes: {
                        let mut changes = ways.at(share, nearer.events);
                        for &(i, a, b) in &colors {
                            let mut event = nearer.events[i].clone();
                            if let RecordedEvent::SetMix { recipe, .. } = &mut event {
                                *recipe =
                                    std::array::from_fn(|j| a[j] * (1. - share) + b[j] * share);
                            }
                            changes.push((i, event));
                        }
                        changes.sort_by_key(|c| c.0);
                        changes
                    },
                }
            })
            .collect();
        Ok(Self {
            plate: plate.into(),
            position,
            hold: request.hold.unwrap_or(1),
            poses,
            unmatched: ways.unmatched,
        })
    }
}

/// The path of a stroke or splatter on the canvas that shows.
fn canvas_path(event: &RecordedEvent) -> Option<&Vec<RecordedSample>> {
    match event {
        RecordedEvent::Stroke {
            samples, surface, ..
        } if *surface == SurfaceKind::Canvas => Some(samples),
        RecordedEvent::Splatter { samples, .. } => Some(samples),
        _ => None,
    }
    .filter(|samples| !samples.is_empty())
}

/// Tells if two events are the same stroke in two poses.
fn same_stroke(a: &RecordedEvent, b: &RecordedEvent) -> bool {
    use RecordedEvent::{Splatter, Stroke};
    match (a, b) {
        (
            Stroke {
                id: a,
                brush: brush_a,
                ink: ink_a,
                charcoal: charcoal_a,
                erase: erase_a,
                ..
            },
            Stroke {
                id: b,
                brush: brush_b,
                ink: ink_b,
                charcoal: charcoal_b,
                erase: erase_b,
                ..
            },
        ) => {
            a == b && (brush_a, ink_a, charcoal_a, erase_a) == (brush_b, ink_b, charcoal_b, erase_b)
        }
        (
            Splatter {
                id: a,
                brush: brush_a,
                ..
            },
            Splatter {
                id: b,
                brush: brush_b,
                ..
            },
        ) => a == b && brush_a == brush_b,
        _ => false,
    }
}

/// The diameter and angle of a stroke.
fn brush(event: &RecordedEvent) -> [f32; 2] {
    match event {
        RecordedEvent::Stroke {
            diameter,
            angle_deg,
            ..
        } => [*diameter, *angle_deg],
        _ => [1., 0.],
    }
}

fn point(sample: &RecordedSample) -> Pos2 {
    Pos2::new(sample.x, sample.y)
}

/// Where each sample lies on its path, from 0 to 1.
fn places(samples: &[RecordedSample]) -> Vec<f32> {
    let mut total = 0.;
    let mut places = vec![0.];
    for pair in samples.windows(2) {
        total += point(&pair[0]).distance(point(&pair[1]));
        places.push(total);
    }
    if total > 1e-3 {
        places.iter_mut().for_each(|place| *place /= total);
    } else {
        let last = (samples.len() - 1).max(1) as f32;
        for (index, place) in places.iter_mut().enumerate() {
            *place = index as f32 / last;
        }
    }
    places
}

fn sample_at(samples: &[RecordedSample], places: &[f32], place: f32) -> RecordedSample {
    let next = places.partition_point(|other| *other < place);
    if next == 0 || samples.len() == 1 {
        return samples[0];
    }
    let next = next.min(samples.len() - 1);
    let (from, to) = (places[next - 1], places[next]);
    let share = ((place - from) / (to - from).max(1e-9)).clamp(0., 1.);
    between(&samples[next - 1], &samples[next], share)
}

/// Both paths with the same number of samples. A bent one has more than before.
fn pair_up(a: &[RecordedSample], b: &[RecordedSample]) -> Vec<[RecordedSample; 2]> {
    if a.len() == b.len() {
        return a.iter().zip(b).map(|(a, b)| [*a, *b]).collect();
    }
    let (places_a, places_b) = (places(a), places(b));
    let mut all = [places_a.as_slice(), &places_b].concat();
    all.sort_by(f32::total_cmp);
    all.dedup_by(|next, kept| *next - *kept < 1e-4);
    // The ends have to stay exact.
    if let Some(last) = all.last_mut().filter(|last| **last > 0.) {
        *last = 1.;
    }
    let at = |place| {
        [
            sample_at(a, &places_a, place),
            sample_at(b, &places_b, place),
        ]
    };
    all.into_iter().map(at).collect()
}

/// A move that takes `from` to `to`, and turns and scales around it.
#[derive(Clone, Copy, Debug)]
struct Motion {
    from: Pos2,
    to: Pos2,
    /// In radians, clockwise on screen.
    turn: f32,
    scale: f32,
    /// The joint, for a part that swings around one.
    joint: Option<Pos2>,
}

impl Motion {
    const NONE: Self = Self {
        from: Pos2::ZERO,
        to: Pos2::ZERO,
        turn: 0.,
        scale: 1.,
        joint: None,
    };

    /// The move that explains the points best.
    fn fit(pairs: &[[Pos2; 2]]) -> Self {
        let count = pairs.len().max(1) as f32;
        let middle = |pose: usize| {
            let sum = (pairs.iter()).fold(Vec2::ZERO, |sum, pair| sum + pair[pose].to_vec2());
            (sum / count).to_pos2()
        };
        let (from, to) = (middle(0), middle(1));
        let (mut along, mut across, mut size) = (0., 0., 0.);
        for [a, b] in pairs {
            let (a, b) = (*a - from, *b - to);
            along += a.dot(b);
            across += a.x * b.y - a.y * b.x;
            size += a.length_sq();
        }
        let scale = along.hypot(across) / size.max(1e-6);
        // Dots don't show a turn, and a mirrored part has none.
        let clear = size > 0.01 && (0.1..=10.).contains(&scale);
        Self {
            from,
            to,
            turn: if clear { across.atan2(along) } else { 0. },
            scale: if clear { scale } else { 1. },
            joint: None,
        }
    }

    fn at(&self, share: f32, point: Pos2) -> Pos2 {
        let turn = Rot2::from_angle(self.turn * share) * self.scale.powf(share);
        match self.joint {
            Some(joint) => joint + turn * (point - joint),
            None => self.from + (self.to - self.from) * share + turn * (point - self.from),
        }
    }

    fn end(&self, point: Pos2) -> Pos2 {
        let turn = Rot2::from_angle(self.turn) * self.scale;
        self.to + turn * (point - self.from)
    }

    /// The point that ends where it started.
    fn still_point(&self) -> Option<Pos2> {
        let turn = Vec2::angled(self.turn) * self.scale;
        // Solves still = to + turn · (still − from) as complex numbers.
        let (left, right) = (
            Vec2::new(1. - turn.x, -turn.y),
            self.to.to_vec2() - turned(turn, self.from.to_vec2()),
        );
        let size = left.length_sq();
        (size > 1e-6).then(|| (turned(Vec2::new(left.x, -left.y), right) / size).to_pos2())
    }

    /// The rest of the way for something that `parent` carries along.
    fn within(&self, parent: &Self) -> Self {
        let back = Rot2::from_angle(-parent.turn) * (1. / parent.scale);
        Self {
            from: self.from,
            to: parent.from + back * (self.to - parent.to),
            turn: short_way(self.turn - parent.turn),
            scale: self.scale / parent.scale,
            joint: None,
        }
    }

    /// Finds the joint of a part with these points.
    fn with_joint(mut self, points: impl Iterator<Item = Pos2>) -> Self {
        let size = points.fold(0., |size: f32, point| size.max(point.distance(self.from)));
        let near = |joint: &Pos2| joint.distance(self.from) <= size * REACH;
        self.joint = self.still_point().filter(near);
        self
    }

    fn explains(&self, pairs: &[[Pos2; 2]]) -> bool {
        (pairs.iter()).all(|[from, to]| self.end(*from).distance(*to) <= STIFF)
    }
}

fn turned(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x)
}

fn short_way(turn: f32) -> f32 {
    (turn + PI).rem_euclid(2. * PI) - PI
}

/// A stroke with its samples in both poses.
struct Way {
    index: usize,
    pairs: Vec<[RecordedSample; 2]>,
    brush: [[f32; 2]; 2],
    /// Its place in [`Ways::motions`].
    motion: usize,
}

struct Ways {
    /// The strokes that change.
    strokes: Vec<Way>,
    /// How parts move within the whole.
    motions: Vec<Motion>,
    /// How the largest part moves, which carries all others.
    whole: Motion,
    /// Strokes that stay as they are.
    same: usize,
    unmatched: usize,
}

struct Part {
    motion: Motion,
    /// How much paint it has.
    weight: f32,
    points: Vec<Pos2>,
}

impl Ways {
    fn new(from: &[RecordedEvent], to: &[RecordedEvent]) -> Self {
        let mut strokes = Vec::new();
        let (mut same, mut still, mut unmatched) = (0, 0., 0);
        for index in 0..from.len().max(to.len()) {
            let [a, b] = [from, to].map(|events| events.get(index));
            let paths = [a, b].map(|event| event.and_then(canvas_path));
            let (Some(a), Some(b), [Some(path_a), Some(path_b)]) = (a, b, paths) else {
                unmatched += paths.iter().flatten().count();
                continue;
            };
            if !same_stroke(a, b) {
                unmatched += 2;
                continue;
            }
            let brush = [brush(a), brush(b)];
            let pairs = pair_up(path_a, path_b);
            let look =
                |sample: &RecordedSample| (sample.x, sample.y, sample.pressure, sample.angle_deg);
            let moves = brush[0] != brush[1]
                || path_a.len() != path_b.len()
                || pairs.iter().any(|[a, b]| look(a) != look(b));
            if moves {
                strokes.push(Way {
                    index,
                    pairs,
                    brush,
                    motion: 0,
                });
            } else {
                same += 1;
                still += weight(&pairs, brush[0][0]);
            }
        }

        // Long strokes tell most about a turn, so they come first.
        let points: Vec<Vec<[Pos2; 2]>> = strokes
            .iter()
            .map(|way| {
                way.pairs
                    .iter()
                    .map(|pair| [0, 1].map(|pose| point(&pair[pose])))
                    .collect()
            })
            .collect();
        let mut order: Vec<usize> = (0..strokes.len()).collect();
        let length = |index: usize| -> f32 {
            (points[index].windows(2))
                .map(|pair| pair[0][0].distance(pair[1][0]))
                .sum()
        };
        order.sort_by(|a, b| length(*b).total_cmp(&length(*a)));

        // Strokes that move together without bending are one part.
        let mut parts: Vec<Part> = Vec::new();
        let mut bent: BTreeMap<(Option<&String>, usize), Vec<usize>> = BTreeMap::new();
        for index in order {
            let way = &mut strokes[index];
            let known = parts
                .iter()
                .position(|part| part.motion.explains(&points[index]));
            let place = known.or_else(|| {
                let motion = Motion::fit(&points[index]);
                motion.explains(&points[index]).then(|| {
                    parts.push(Part {
                        motion,
                        weight: 0.,
                        points: Vec::new(),
                    });
                    parts.len() - 1
                })
            });
            match place {
                Some(place) => {
                    way.motion = place;
                    parts[place].weight += weight(&way.pairs, way.brush[0][0]);
                    parts[place]
                        .points
                        .extend(points[index].iter().map(|pair| pair[0]));
                }
                None => {
                    // Bent strokes of a group follow its common move.
                    let group = crate::stroke_parts::group(&from[way.index]);
                    let alone = if group.is_some() { 0 } else { index + 1 };
                    bent.entry((group, alone)).or_default().push(index);
                }
            }
        }
        let whole = (parts.iter())
            .max_by(|a, b| a.weight.total_cmp(&b.weight))
            .filter(|part| part.weight > still)
            .map_or(Motion::NONE, |part| {
                part.motion.with_joint(part.points.iter().copied())
            });
        for indexes in bent.into_values() {
            let all: Vec<_> = (indexes.iter())
                .flat_map(|index| &points[*index])
                .copied()
                .collect();
            for index in indexes {
                strokes[index].motion = parts.len();
            }
            parts.push(Part {
                motion: Motion::fit(&all),
                weight: 0.,
                points: all.iter().map(|pair| pair[0]).collect(),
            });
        }
        let motions = (parts.into_iter())
            .map(|part| {
                part.motion
                    .within(&whole)
                    .with_joint(part.points.into_iter())
            })
            .collect();
        Self {
            strokes,
            motions,
            whole,
            same,
            unmatched,
        }
    }

    /// The changed strokes part of the way, for a copy of the pose with these `events`.
    fn at(&self, share: f32, events: &[RecordedEvent]) -> Vec<(usize, RecordedEvent)> {
        let change = |way: &Way| {
            let own = &self.motions[way.motion];
            let turned = (own.turn + self.whole.turn).to_degrees();
            // The brush turns with its part, and the short way for what is left.
            let turn = |a: f32, b: f32| {
                let rest = (b - a - turned + 180.).rem_euclid(360.) - 180.;
                a + (turned + rest) * share
            };
            let path = (way.pairs.iter())
                .map(|[a, b]| {
                    let carried = self.whole.at(share, own.at(share, point(a)));
                    let bent = point(b) - self.whole.end(own.end(point(a)));
                    let at = carried + bent * share;
                    RecordedSample {
                        x: at.x,
                        y: at.y,
                        angle_deg: match (a.angle_deg, b.angle_deg) {
                            (Some(a), Some(b)) => Some(turn(a, b)),
                            (a, b) => a.or(b),
                        },
                        ..between(a, b, share)
                    }
                })
                .collect();
            let mut event = events[way.index].clone();
            let [a, b] = way.brush;
            match &mut event {
                RecordedEvent::Stroke {
                    diameter,
                    angle_deg,
                    samples,
                    ..
                } => {
                    *diameter = a[0] + (b[0] - a[0]) * share;
                    *angle_deg = turn(a[1], b[1]);
                    *samples = path;
                }
                RecordedEvent::Splatter { samples, .. } => *samples = path,
                _ => unreachable!("only strokes and splatters have a path"),
            }
            (way.index, event)
        };
        self.strokes.iter().map(change).collect()
    }
}

/// About how much of the canvas a stroke covers.
fn weight(pairs: &[[RecordedSample; 2]], diameter: f32) -> f32 {
    let length: f32 = (pairs.windows(2))
        .map(|pair| point(&pair[0][0]).distance(point(&pair[1][0])))
        .sum();
    (length + diameter) * diameter
}

/// Where in-betweens are painted: the window, or a session without one.
pub trait Studio {
    fn run(&mut self, request: PlateRequest) -> Result<Value, String>;
    /// The drawing on the easel and the number of its events.
    fn on_easel(&self) -> (&str, usize);
    fn start(
        &self,
        mover: &mut StrokeMover,
        changes: Vec<(usize, RecordedEvent)>,
    ) -> Result<(), String>;
    fn repaint(&self, mover: &mut StrokeMover) -> Result<Option<Moved>, String>;
    fn put(&mut self, moved: Moved);
    /// The request that returns to this drawing, or else to this frame.
    fn way_back(&self, drawing: &str, frame: u32, plate: String) -> PlateRequest;
}

/// Paints in-betweens step by step.
pub struct Painter {
    plan: Plan,
    waiting: VecDeque<Pose>,
    /// The pose that `mover` has painted most of already.
    pose: String,
    mover: StrokeMover,
    /// The drawing and event count that has to be on the easel while `mover` works.
    painting: Option<(String, usize)>,
    /// The drawing, frame and plate to return to.
    back: (String, u32, String),
    /// The new drawings.
    pub made: Vec<String>,
}

impl Painter {
    /// `drawing`, `frame` and `plate` are on the easel now.
    pub fn new(mut plan: Plan, drawing: &str, frame: u32, plate: &str) -> Self {
        Self {
            waiting: std::mem::take(&mut plan.poses).into(),
            plan,
            pose: String::new(),
            mover: StrokeMover::default(),
            painting: None,
            back: (drawing.into(), frame, plate.into()),
            made: Vec::new(),
        }
    }

    /// The number of finished drawings, and of all.
    pub fn progress(&self) -> (usize, usize) {
        let made = self.made.len() - usize::from(self.painting.is_some());
        (made, self.made.len() + self.waiting.len())
    }

    /// Does a little more while the canvas is at rest. Returns the unmatched strokes in the
    /// end. After a failure there are no new drawings.
    pub fn step(&mut self, studio: &mut impl Studio) -> Option<Result<usize, String>> {
        let result = match self.advance(studio) {
            Ok(false) => return None,
            Ok(true) => Ok(self.plan.unmatched),
            Err(message) => Err(message),
        };
        let (drawing, frame, plate) = self.back.clone();
        let _ = studio.run(studio.way_back(&drawing, frame, plate));
        if result.is_err() {
            remove(&std::mem::take(&mut self.made), studio);
        }
        Some(result)
    }

    fn advance(&mut self, studio: &mut impl Studio) -> Result<bool, String> {
        if let Some((drawing, events)) = &self.painting {
            if studio.on_easel() != (drawing, *events) {
                return Err("The painting changed in the meantime.".into());
            }
            if let Some(moved) = studio.repaint(&mut self.mover)? {
                studio.put(moved);
                self.painting = None;
            }
            return Ok(false);
        }
        let Some(pose) = self.waiting.pop_front() else {
            return Ok(true);
        };
        studio.run(PlateRequest::AddDrawing {
            plate: Some(self.plan.plate.clone()),
            copy_of: Some(pose.copy_of.clone()),
            position: Some(self.plan.position + self.made.len()),
            hold: Some(self.plan.hold),
        })?;
        let (drawing, events) = studio.on_easel();
        let drawing = drawing.to_owned();
        self.made.push(drawing.clone());
        let change = DrawingChange {
            offset: Some(pose.offset),
            ..Default::default()
        };
        studio.run(PlateRequest::ChangeDrawing {
            drawing: drawing.clone(),
            change,
        })?;
        if !pose.changes.is_empty() {
            if self.pose != pose.copy_of {
                self.pose = pose.copy_of;
                self.mover = StrokeMover::default();
            }
            studio.start(&mut self.mover, pose.changes)?;
            self.painting = Some((drawing, events));
        }
        Ok(false)
    }
}

/// Deletes in-betweens again. None of them may be on the easel.
pub fn remove(drawings: &[String], studio: &mut impl Studio) {
    for drawing in drawings {
        let _ = studio.run(PlateRequest::DeleteDrawing {
            drawing: drawing.clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke_parts::{path, Transform};
    use serde_json::json;

    fn stroke(id: &str, group: &str, points: &[[f32; 2]]) -> RecordedEvent {
        let samples: Vec<_> = (points.iter().enumerate())
            .map(|(index, [x, y])| {
                json!({"x": x, "y": y, "pressure": 1, "timestamp_ms": index * 50})
            })
            .collect();
        serde_json::from_value(json!({"type": "stroke", "id": id, "group": group,
            "surface": "canvas", "brush": "flat", "diameter": 10, "samples": samples}))
        .unwrap()
    }

    /// A long still body, and a tail of two strokes that starts at its end.
    fn fish() -> Vec<RecordedEvent> {
        vec![
            stroke("body", "body", &[[100., 100.], [400., 100.]]),
            stroke("up", "tail", &[[100., 100.], [40., 80.]]),
            stroke("down", "tail", &[[100., 100.], [40., 120.]]),
        ]
    }

    fn turn(events: &mut [RecordedEvent], indexes: &[usize], pivot: [f32; 2], turn_deg: f32) {
        let transform = Transform {
            pivot: pivot.into(),
            turn_deg,
            scale: 1.,
            by: Vec2::ZERO,
        };
        indexes
            .iter()
            .for_each(|index| transform.apply(&mut events[*index]));
    }

    fn at(events: &[(usize, RecordedEvent)], index: usize, sample: usize) -> Pos2 {
        let (_, event) = events.iter().find(|(place, _)| *place == index).unwrap();
        point(&path(event).unwrap().0[sample])
    }

    fn near(a: Pos2, b: [f32; 2]) {
        assert!(a.distance(b.into()) < 0.1, "{a:?} is not {b:?}");
    }

    #[test]
    fn a_tail_swings_around_its_joint() {
        let from = fish();
        let mut to = fish();
        turn(&mut to, &[1, 2], [100., 100.], 90.);
        let ways = Ways::new(&from, &to);
        assert_eq!((ways.strokes.len(), ways.same, ways.unmatched), (2, 1, 0));
        let half = ways.at(0.5, &from);
        near(at(&half, 1, 0), [100., 100.]);
        // It keeps its length on the way, and the brush turns with it.
        let mut expected = fish();
        turn(&mut expected, &[1, 2], [100., 100.], 45.);
        let tip = point(&path(&expected[1]).unwrap().0[1]);
        near(at(&half, 1, 1), tip.into());
        assert!((brush(&half[0].1)[1] - 45.).abs() < 0.01);
        for (share, pose) in [(0., &from), (1., &to)] {
            let ends = ways.at(share, &from);
            near(at(&ends, 2, 1), point(&path(&pose[2]).unwrap().0[1]).into());
        }
    }

    #[test]
    fn a_tail_stays_on_a_body_that_travels() {
        let from = fish();
        let mut to = fish();
        turn(&mut to, &[1, 2], [100., 100.], 50.);
        let travel = Transform {
            pivot: Pos2::ZERO,
            turn_deg: 0.,
            scale: 1.,
            by: Vec2::new(500., 40.),
        };
        to.iter_mut().for_each(|event| travel.apply(event));
        let half = Ways::new(&from, &to).at(0.5, &from);
        near(at(&half, 0, 0), [350., 120.]);
        near(at(&half, 1, 0), [350., 120.]);
        near(at(&half, 2, 0), [350., 120.]);
    }

    #[test]
    fn bent_strokes_and_new_ones() {
        let from = fish();
        let mut to = fish();
        // Bending adds samples. The ends keep their place.
        to[0] = stroke("body", "body", &[[100., 100.], [250., 140.], [400., 100.]]);
        to.push(stroke("eye", "", &[[380., 95.]]));
        let ways = Ways::new(&from, &to);
        assert_eq!((ways.strokes.len(), ways.unmatched), (1, 1));
        let half = ways.at(0.5, &from);
        near(at(&half, 0, 0), [100., 100.]);
        near(at(&half, 0, 1), [250., 120.]);
        near(at(&half, 0, 2), [400., 100.]);
    }

    #[test]
    fn plans_ease_and_refuse_unrelated_drawings() {
        let from = fish();
        let mut to = fish();
        turn(&mut to, &[1, 2], [100., 100.], 40.);
        fn key<'a>(id: &'a str, x: i32, events: &'a [RecordedEvent]) -> Key<'a> {
            let offset = [x, 0];
            Key { id, offset, events }
        }
        let request = |count, ease| Request {
            from: None,
            to: None,
            count,
            ease,
            hold: None,
        };
        let plan = |ease| {
            let (a, b) = (key("a", 0, &from), key("b", 100, &to));
            Plan::new(&request(3, ease), "plate-1", 2, a, b).unwrap()
        };
        let offsets = |ease| {
            plan(ease)
                .poses
                .iter()
                .map(|pose| pose.offset[0])
                .collect::<Vec<_>>()
        };
        assert_eq!(offsets(Ease::Even), [25, 50, 75]);
        assert_eq!(offsets(Ease::Both), [16, 50, 84]);
        assert_eq!(offsets(Ease::SpeedUp), [6, 25, 56]);
        assert_eq!(offsets(Ease::SlowDown), [44, 75, 94]);
        let copies: Vec<_> = plan(Ease::Both)
            .poses
            .into_iter()
            .map(|pose| pose.copy_of)
            .collect();
        assert_eq!(copies, ["a", "b", "b"]);

        let refused = |count, to: &[RecordedEvent]| {
            let (a, b) = (key("a", 0, &from), key("b", 0, to));
            Plan::new(&request(count, Ease::Even), "plate-1", 2, a, b)
                .err()
                .unwrap()
        };
        assert!(refused(0, &to).contains("count"));
        assert!(refused(3, &from).contains("Nothing moves"));
        assert!(refused(3, &[stroke("x", "", &[[0., 0.], [9., 9.]])]).contains("in common"));
    }
}
