//! Parts: strokes that share a group name, such as a tail or an arm. This picks them,
//! and moves, turns and scales them together.

use crate::recording::{RecordedEvent, RecordedSample, Recording, SurfaceKind};
use egui::{emath::Rot2, Pos2, Rect, Vec2};
use std::collections::BTreeMap;

/// Places along a path that tell if most of it lies inside a loop.
const CHECKED_PLACES: usize = 24;

/// The path and brush diameter of a stroke or splatter.
pub fn path(event: &RecordedEvent) -> Option<(&[RecordedSample], f32)> {
    match event {
        RecordedEvent::Stroke {
            samples, diameter, ..
        } => Some((samples, *diameter)),
        RecordedEvent::Splatter { samples, .. } => Some((samples, 0.)),
        _ => None,
    }
}

pub fn group(event: &RecordedEvent) -> Option<&String> {
    match event {
        RecordedEvent::Stroke { group, .. } | RecordedEvent::Splatter { group, .. } => {
            group.as_ref()
        }
        _ => None,
    }
}

/// Puts a stroke in a group, or takes it out of its group.
pub fn set_group(event: &mut RecordedEvent, name: Option<&str>) {
    if let RecordedEvent::Stroke { group, .. } | RecordedEvent::Splatter { group, .. } = event {
        *group = name.map(str::to_owned);
    }
}

/// Paint on the canvas that can still be moved, the topmost last.
pub fn movable(
    recording: &Recording,
) -> impl DoubleEndedIterator<Item = (usize, &RecordedEvent)> + '_ {
    let covers = |event: &RecordedEvent| {
        matches!(
            event,
            RecordedEvent::Clear {
                surface: SurfaceKind::Canvas
            } | RecordedEvent::ImportUnderlayer { .. }
        )
    };
    let events = &recording.events;
    let start = events.iter().rposition(covers).map_or(0, |last| last + 1);
    events[start..]
        .iter()
        .enumerate()
        .map(move |(index, event)| (start + index, event))
        .filter(|(_, event)| match event {
            RecordedEvent::Stroke {
                surface: SurfaceKind::Canvas,
                ink: false,
                charcoal: false,
                samples,
                ..
            }
            | RecordedEvent::Splatter { samples, .. } => !samples.is_empty(),
            _ => false,
        })
}

/// The strokes of a part, and how many each one has.
pub fn parts(recording: &Recording) -> BTreeMap<&str, usize> {
    let mut parts = BTreeMap::new();
    for name in movable(recording).filter_map(|(_, event)| group(event)) {
        *parts.entry(name.as_str()).or_default() += 1;
    }
    parts
}

pub fn strokes_of(recording: &Recording, part: &str) -> Vec<usize> {
    movable(recording)
        .filter(|(_, event)| group(event).is_some_and(|name| name == part))
        .map(|(index, _)| index)
        .collect()
}

/// The whole part that a stroke belongs to, or only the stroke.
pub fn part_with(recording: &Recording, stroke: usize) -> Vec<usize> {
    match recording.events.get(stroke).and_then(group) {
        Some(part) => strokes_of(recording, part),
        None => vec![stroke],
    }
}

/// The name of the part that has exactly these strokes.
pub fn name_of<'a>(recording: &'a Recording, strokes: &[usize]) -> Option<&'a str> {
    let part = group(recording.events.get(*strokes.first()?)?)?;
    (strokes_of(recording, part) == strokes).then_some(part)
}

/// Tells if at least half of a path lies inside a closed loop.
pub fn mostly_inside(samples: &[RecordedSample], outline: &[Pos2]) -> bool {
    let inside = |point: Pos2| {
        let next = outline.iter().cycle().skip(1);
        let crossed = outline.iter().zip(next).filter(|(a, b)| {
            (a.y > point.y) != (b.y > point.y)
                && point.x < a.x + (b.x - a.x) * (point.y - a.y) / (b.y - a.y)
        });
        crossed.count() % 2 == 1
    };
    let length: f32 = samples
        .windows(2)
        .map(|pair| (pair[0].x - pair[1].x).hypot(pair[0].y - pair[1].y))
        .sum();
    let along = |place| length * (place as f32 + 0.5) / CHECKED_PLACES as f32;
    let places: Vec<_> = (0..CHECKED_PLACES).map(along).collect();
    let mut points = crate::stroke_move::positions(samples, &places);
    if points.is_empty() {
        points.extend(samples.iter().map(|sample| Pos2::new(sample.x, sample.y)));
    }
    let count = points.iter().filter(|point| inside(**point)).count();
    count > 0 && count * 2 >= points.len()
}

pub fn strokes_inside(recording: &Recording, outline: &[Pos2]) -> Vec<usize> {
    movable(recording)
        .filter(|(_, event)| path(event).is_some_and(|(path, _)| mostly_inside(path, outline)))
        .map(|(index, _)| index)
        .collect()
}

pub fn bounds<'a>(samples: impl Iterator<Item = &'a RecordedSample>) -> Rect {
    samples.fold(Rect::NOTHING, |mut bounds, sample| {
        bounds.extend_with(Pos2::new(sample.x, sample.y));
        bounds
    })
}

/// Turns and scales around a point, then moves.
#[derive(Clone, Copy, Debug)]
pub struct Transform {
    pub pivot: Pos2,
    /// Clockwise on screen.
    pub turn_deg: f32,
    pub scale: f32,
    pub by: Vec2,
}

impl Transform {
    pub fn point(&self, point: Pos2) -> Pos2 {
        let turn = Rot2::from_angle(self.turn_deg.to_radians());
        self.pivot + turn * (point - self.pivot) * self.scale + self.by
    }

    pub fn path(&self, samples: &mut [RecordedSample]) {
        for sample in samples {
            let to = self.point(Pos2::new(sample.x, sample.y));
            (sample.x, sample.y) = (to.x, to.y);
            if let Some(angle) = &mut sample.angle_deg {
                *angle += self.turn_deg;
            }
        }
    }

    /// Changes a stroke with its brush, so the paint keeps its shape.
    pub fn apply(&self, event: &mut RecordedEvent) {
        match event {
            RecordedEvent::Stroke {
                diameter,
                angle_deg,
                samples,
                ..
            } => {
                *diameter = (*diameter * self.scale).max(1.);
                *angle_deg += self.turn_deg;
                self.path(samples);
            }
            RecordedEvent::Splatter { samples, .. } => self.path(samples),
            _ => {}
        }
    }
}

/// The handles around a part.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub corners: [Pos2; 4],
    pub turn: Pos2,
    pub pivot: Pos2,
}

impl Frame {
    /// `gap` keeps the handles off the paint. They stay on a canvas of this `size`, where
    /// the pointer can reach them.
    pub fn new(area: Rect, pivot: Option<Pos2>, gap: f32, size: Vec2) -> Self {
        let edge = (gap * 0.25).min(size.min_elem() * 0.5);
        let reachable = Rect::from_min_size(Pos2::ZERO, size).shrink(edge);
        let frame = area.expand(gap * 0.5);
        let above = Pos2::new(area.center().x, frame.top() - gap);
        let below = Pos2::new(area.center().x, frame.bottom() + gap);
        let turn = if above.y < reachable.top() && below.y <= reachable.bottom() {
            below
        } else {
            above
        };
        Self {
            corners: [
                frame.left_top(),
                frame.right_top(),
                frame.right_bottom(),
                frame.left_bottom(),
            ]
            .map(|corner| reachable.clamp(corner)),
            turn: reachable.clamp(turn),
            pivot: reachable.clamp(pivot.unwrap_or(area.center())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn recording() -> Recording {
        let stroke = |group: Option<&str>, y: f32| {
            json!({"type": "stroke", "group": group, "surface": "canvas", "brush": "round",
                "diameter": 10, "samples": [
                    {"x": 0, "y": y, "pressure": 1, "timestamp_ms": 0},
                    {"x": 100, "y": y, "pressure": 1, "timestamp_ms": 50}]})
        };
        Recording {
            events: serde_json::from_value(json!([
                stroke(Some("tail"), 5.),
                {"type": "clear", "surface": "canvas"},
                stroke(Some("tail"), 10.),
                stroke(None, 20.),
                stroke(Some("tail"), 30.),
                {"type": "dry_canvas"},
            ]))
            .unwrap(),
            ..Default::default()
        }
    }

    #[test]
    fn parts_hold_the_strokes_that_still_show() {
        let mut recording = recording();
        assert_eq!(part_with(&recording, 4), [2, 4]);
        assert_eq!(part_with(&recording, 3), [3]);
        assert_eq!(name_of(&recording, &[2, 4]), Some("tail"));
        assert_eq!(name_of(&recording, &[2]), None);
        set_group(&mut recording.events[3], Some("body"));
        assert_eq!(
            parts(&recording),
            BTreeMap::from([("body", 1), ("tail", 2)])
        );
    }

    #[test]
    fn a_loop_takes_strokes_that_are_mostly_inside() {
        let recording = recording();
        let around = |right: f32| {
            [(-5., 0.), (right, 0.), (right, 25.), (-5., 25.)].map(|(x, y)| Pos2::new(x, y))
        };
        assert_eq!(strokes_inside(&recording, &around(60.)), [2, 3]);
        assert!(strokes_inside(&recording, &around(40.)).is_empty());
    }

    #[test]
    fn turning_back_and_forth_ends_where_it_started() {
        let recording = recording();
        let turn = |turn_deg, scale| Transform {
            pivot: Pos2::new(30., 40.),
            turn_deg,
            scale,
            by: Vec2::ZERO,
        };
        let mut event = recording.events[2].clone();
        turn(90., 2.).apply(&mut event);
        let (samples, diameter) = path(&event).unwrap();
        assert!((samples[0].x - 90.).abs() < 0.01 && (samples[0].y + 20.).abs() < 0.01);
        assert_eq!(diameter, 20.);
        turn(-90., 0.5).apply(&mut event);
        let (samples, _) = path(&event).unwrap();
        assert!(samples[0].x.abs() < 0.01 && (samples[0].y - 10.).abs() < 0.01);
    }
}
