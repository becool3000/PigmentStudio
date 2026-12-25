//! Changes finished strokes for agents: move, bend, redraw, restyle or delete them,
//! alone or as a group. One request repaints once and undoes in one step.

use super::ServeSession;
use crate::recording::{BrushKind, RecordedEvent, RecordedSample, Recording, StrokeEdit};
use crate::stroke_move::bent_around;
use egui::{Pos2, Vec2};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const MAX_UNDO: usize = 16;
const MAX_CHANGES: usize = 64;
const MAX_PATH_SAMPLES: usize = 8192;

/// Names strokes by `id`, `ids` or `group`. A group covers its canvas strokes only.
macro_rules! changes {
    ($($(#[$doc:meta])* $name:ident { $($(#[$field_doc:meta])* $field:ident: $kind:ty),* $(,)? })*) => {
        #[derive(Clone, Debug, Deserialize)]
        #[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
        pub enum StrokeChange {
            $($(#[$doc])* $name {
                #[serde(default)]
                id: Option<String>,
                #[serde(default)]
                ids: Vec<String>,
                #[serde(default)]
                group: Option<String>,
                $($(#[$field_doc])* $field: $kind,)*
            },)*
        }

        impl StrokeChange {
            fn target(&self) -> (Option<&String>, &[String], Option<&String>) {
                match self {
                    $(Self::$name { id, ids, group, .. } => (id.as_ref(), ids, group.as_ref()),)*
                }
            }
        }
    };
}

changes! {
    Move {
        #[serde(default)]
        dx: f32,
        #[serde(default)]
        dy: f32,
        /// Clockwise on screen.
        #[serde(default)]
        rotate_deg: f32,
        #[serde(default = "one")]
        scale: f32,
        /// Rotates and scales around this point. The middle of the strokes otherwise.
        #[serde(default)]
        pivot: Option<[f32; 2]>,
    }
    Bend {
        at: [f32; 2],
        #[serde(default)]
        dx: f32,
        #[serde(default)]
        dy: f32,
        /// The pull fades to nothing at this distance from `at`.
        reach: f32,
    }
    Path {
        samples: Vec<PathSample>,
    }
    Edit {
        #[serde(default)]
        diameter: Option<f32>,
        #[serde(default)]
        angle_deg: Option<f32>,
        #[serde(default)]
        pressure_scale: Option<f32>,
        #[serde(default)]
        brush: Option<BrushKind>,
        #[serde(default)]
        set_group: Option<String>,
    }
    Delete {}
}

fn one() -> f32 {
    1.
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathSample {
    x: f32,
    y: f32,
    pressure: f32,
    #[serde(default)]
    timestamp_ms: u32,
    #[serde(default)]
    angle_deg: Option<f32>,
}

/// What undoing a change brings back.
pub(super) struct StrokeUndo {
    events: Vec<RecordedEvent>,
    from: usize,
    /// The number of events right after the change.
    events_after: usize,
}

struct Mark<'a> {
    id: Option<&'a String>,
    group: Option<&'a String>,
    on_canvas: bool,
    samples: &'a [RecordedSample],
}

/// Strokes and splatters have a path. Strokes without samples were deleted.
fn mark(event: &RecordedEvent) -> Option<Mark<'_>> {
    let mark = match event {
        RecordedEvent::Stroke {
            id,
            group,
            samples,
            surface,
            ..
        } => Mark {
            id: id.as_ref(),
            group: group.as_ref(),
            on_canvas: *surface == crate::recording::SurfaceKind::Canvas,
            samples,
        },
        RecordedEvent::Splatter {
            id, group, samples, ..
        } => Mark {
            id: id.as_ref(),
            group: group.as_ref(),
            on_canvas: true,
            samples,
        },
        _ => return None,
    };
    (!mark.samples.is_empty()).then_some(mark)
}

fn samples_mut(event: &mut RecordedEvent) -> Option<&mut Vec<RecordedSample>> {
    match event {
        RecordedEvent::Stroke { samples, .. } | RecordedEvent::Splatter { samples, .. } => {
            Some(samples)
        }
        _ => None,
    }
}

fn find(
    events: &[RecordedEvent],
    (id, ids, group): (Option<&String>, &[String], Option<&String>),
) -> Result<Vec<usize>, String> {
    let ids: Vec<_> = id.into_iter().chain(ids).collect();
    if ids.is_empty() == group.is_none() {
        return Err("Name the strokes with either id, ids or group.".into());
    }
    let marks = || {
        events
            .iter()
            .enumerate()
            .filter_map(|(index, event)| Some((index, mark(event)?)))
    };
    let mut found: Vec<usize> = if let Some(group) = group {
        marks()
            .filter(|(_, mark)| mark.on_canvas && mark.group == Some(group))
            .map(|(index, _)| index)
            .collect()
    } else {
        ids.into_iter()
            .map(|id| {
                marks()
                    .find(|(_, mark)| mark.id == Some(id))
                    .map(|(index, _)| index)
                    .ok_or_else(|| format!("Stroke id '{id}' not found."))
            })
            .collect::<Result<_, _>>()?
    };
    if found.is_empty() {
        return Err(format!(
            "No canvas strokes in group '{}'. Send read_strokes to list the groups.",
            group.map_or("", |group| group)
        ));
    }
    found.sort_unstable();
    found.dedup();
    Ok(found)
}

fn bounds<'a>(samples: impl Iterator<Item = &'a RecordedSample>) -> egui::Rect {
    samples.fold(egui::Rect::NOTHING, |mut bounds, sample| {
        bounds.extend_with(Pos2::new(sample.x, sample.y));
        bounds
    })
}

fn apply(events: &mut Vec<RecordedEvent>, change: &StrokeChange) -> Result<Vec<usize>, String> {
    let targets = find(events, change.target())?;
    let finite = |values: &[f32]| {
        if values.iter().all(|value| value.is_finite()) {
            Ok(())
        } else {
            Err("Use finite numbers.".to_owned())
        }
    };
    match change {
        StrokeChange::Move {
            dx,
            dy,
            rotate_deg,
            scale,
            pivot,
            ..
        } => {
            finite(&[*dx, *dy, *rotate_deg])?;
            if !(0.05..=20.).contains(scale) {
                return Err("scale must be 0.05 to 20.".into());
            }
            let pivot = match pivot {
                Some(point) => {
                    finite(point)?;
                    Pos2::from(*point)
                }
                None => bounds(
                    targets
                        .iter()
                        .filter_map(|index| mark(&events[*index]))
                        .flat_map(|mark| mark.samples),
                )
                .center(),
            };
            let turn = egui::emath::Rot2::from_angle(rotate_deg.to_radians());
            for &index in &targets {
                if let RecordedEvent::Stroke {
                    diameter,
                    angle_deg,
                    ..
                } = &mut events[index]
                {
                    *diameter = (*diameter * scale).max(1.);
                    *angle_deg += rotate_deg;
                }
                for sample in samples_mut(&mut events[index]).into_iter().flatten() {
                    let from = Pos2::new(sample.x, sample.y) - pivot;
                    let to = pivot + turn * from * *scale + Vec2::new(*dx, *dy);
                    (sample.x, sample.y) = (to.x, to.y);
                    if let Some(angle) = &mut sample.angle_deg {
                        *angle += rotate_deg;
                    }
                }
            }
        }
        StrokeChange::Bend {
            at, dx, dy, reach, ..
        } => {
            finite(&[at[0], at[1], *dx, *dy, *reach])?;
            if *reach < 1. {
                return Err("reach must be at least 1 px.".into());
            }
            let mut bent = false;
            for &index in &targets {
                let samples = samples_mut(&mut events[index]).expect("targets have samples");
                if let Some(path) =
                    bent_around(samples, Pos2::from(*at), Vec2::new(*dx, *dy), *reach)
                {
                    *samples = path;
                    bent = true;
                }
            }
            if !bent {
                return Err(format!(
                    "None of these strokes come within {reach} px of [{}, {}].",
                    at[0], at[1]
                ));
            }
        }
        StrokeChange::Path { samples, .. } => {
            let [index] = targets[..] else {
                return Err("path changes one stroke at a time. Name it with id.".into());
            };
            if samples.is_empty() || samples.len() > MAX_PATH_SAMPLES {
                return Err(format!("A path needs 1 to {MAX_PATH_SAMPLES} samples."));
            }
            for sample in samples {
                finite(&[sample.x, sample.y, sample.angle_deg.unwrap_or(0.)])?;
                if !(0. ..=1.).contains(&sample.pressure) {
                    return Err("Pressure must be 0 to 1.".into());
                }
            }
            if samples
                .windows(2)
                .any(|pair| pair[0].timestamp_ms > pair[1].timestamp_ms)
            {
                return Err("Stroke sample timestamps must be nondecreasing.".into());
            }
            *samples_mut(&mut events[index]).expect("targets have samples") = samples
                .iter()
                .map(|sample| RecordedSample {
                    x: sample.x,
                    y: sample.y,
                    pressure: sample.pressure,
                    timestamp_ms: sample.timestamp_ms,
                    angle_deg: sample.angle_deg,
                })
                .collect();
        }
        StrokeChange::Edit {
            diameter,
            angle_deg,
            pressure_scale,
            brush,
            set_group,
            ..
        } => {
            let numbers = [*diameter, *angle_deg, *pressure_scale].map(|value| value.unwrap_or(1.));
            finite(&numbers)?;
            let edit = StrokeEdit {
                diameter: *diameter,
                angle_deg: *angle_deg,
                pressure_scale: *pressure_scale,
                brush: *brush,
                group: set_group.clone(),
            };
            for &index in &targets {
                crate::recording::edit_event(&mut events[index], &edit);
            }
        }
        StrokeChange::Delete { .. } => {
            for index in targets.iter().rev() {
                events.remove(*index);
            }
        }
    }
    Ok(targets)
}

/// Applies every change or none. Returns the first event to repaint and the ids changed.
fn apply_all(
    events: &mut Vec<RecordedEvent>,
    changes: &[StrokeChange],
) -> Result<(usize, Vec<String>), String> {
    if changes.is_empty() || changes.len() > MAX_CHANGES {
        return Err(format!("Send 1 to {MAX_CHANGES} changes."));
    }
    let mut first = events.len();
    let mut ids = Vec::new();
    for (number, change) in changes.iter().enumerate() {
        let before: Vec<_> = events
            .iter()
            .map(|event| mark(event).and_then(|mark| mark.id.cloned()))
            .collect();
        let targets = apply(events, change)
            .map_err(|err| format!("changes[{number}]: {err} Nothing was changed."))?;
        // Deleting only shifts events after the first one that changed.
        first = first.min(targets[0]);
        for id in targets.iter().filter_map(|index| before[*index].clone()) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    Ok((first, ids))
}

impl ServeSession {
    pub(super) fn change_strokes(
        &mut self,
        changes: &[StrokeChange],
        expected_revision: Option<u64>,
    ) -> Result<Value, String> {
        if let Some(expected) = expected_revision {
            self.check_revision(expected)?;
        }
        let mut changed = Vec::new();
        let from = self.change_recording(|recording| {
            let (from, ids) = apply_all(&mut recording.events, changes)?;
            changed = ids;
            Ok(from)
        })?;
        Ok(json!({
            "changed_ids": changed,
            "repainted_events": self.recording.events.len() - from,
            "revision": self.revision,
            "stroke_undo_depth": self.stroke_undo.len(),
        }))
    }

    /// Changes earlier events and repaints from the first one that `change` returns.
    /// When that fails, the painting stays as it was.
    pub(super) fn change_recording(
        &mut self,
        change: impl FnOnce(&mut Recording) -> Result<usize, String>,
    ) -> Result<usize, String> {
        if self.applied_len != self.recording.events.len() {
            return Err("The recording is incomplete. Load a valid one first.".into());
        }
        let before = self.recording.events.clone();
        let from = match change(&mut self.recording) {
            Ok(from) => from,
            Err(err) => {
                self.recording.events = before;
                return Err(err);
            }
        };
        self.start_batch_undo_boundary();
        if let Err(err) = self.replay_from(from) {
            self.recording.events = before;
            self.replay_from(from)?;
            return Err(err);
        }
        if self.stroke_undo.len() == MAX_UNDO {
            self.stroke_undo.pop_front();
        }
        self.stroke_undo.push_back(StrokeUndo {
            events: before,
            from,
            events_after: self.recording.events.len(),
        });
        Ok(from)
    }

    pub(super) fn undo_strokes(&mut self, expected_revision: Option<u64>) -> Result<Value, String> {
        if let Some(expected) = expected_revision {
            self.check_revision(expected)?;
        }
        let last = self
            .stroke_undo
            .back()
            .ok_or("There is no stroke change to undo.")?;
        if last.events_after != self.recording.events.len() || !self.batch_undo.is_empty() {
            return Err("Undo the batches painted since that stroke change first.".into());
        }
        let undo = self.stroke_undo.pop_back().expect("checked above");
        self.start_batch_undo_boundary();
        self.recording.events = undo.events;
        self.replay_from(undo.from)?;
        Ok(json!({
            "events": self.recording.events.len(),
            "revision": self.revision,
            "stroke_undo_depth": self.stroke_undo.len(),
        }))
    }

    /// Describes strokes, or lists the groups when none are named.
    pub(super) fn read_strokes(
        &self,
        id: Option<String>,
        ids: Vec<String>,
        group: Option<String>,
        samples: bool,
    ) -> Result<Value, String> {
        let events = &self.recording.events;
        let rect = |bounds: egui::Rect| {
            [bounds.min.x, bounds.min.y, bounds.width(), bounds.height()].map(f32::round)
        };
        if id.is_none() && ids.is_empty() && group.is_none() {
            let mut groups = BTreeMap::<&str, (usize, egui::Rect)>::new();
            let mut ungrouped = 0;
            for mark in events.iter().filter_map(mark).filter(|mark| mark.on_canvas) {
                let Some(group) = mark.group else {
                    ungrouped += 1;
                    continue;
                };
                let entry = groups.entry(group).or_insert((0, egui::Rect::NOTHING));
                entry.0 += 1;
                entry.1 = entry.1.union(bounds(mark.samples.iter()));
            }
            let groups: Vec<_> = groups
                .into_iter()
                .map(|(name, (strokes, area))| {
                    json!({"group": name, "strokes": strokes, "path_bounds": rect(area)})
                })
                .collect();
            return Ok(json!({"groups": groups, "ungrouped_strokes": ungrouped}));
        }
        let strokes: Vec<_> = find(events, (id.as_ref(), &ids, group.as_ref()))?
            .into_iter()
            .filter_map(|index| Some((index, mark(&events[index])?)))
            .map(|(index, mark)| {
                let ends = [mark.samples.first(), mark.samples.last()]
                    .map(|sample| sample.map(|sample| [sample.x, sample.y]));
                let mut stroke = json!({
                    "index": index, "id": mark.id, "group": mark.group,
                    "path_bounds": rect(bounds(mark.samples.iter())),
                    "start": ends[0], "end": ends[1], "sample_count": mark.samples.len(),
                });
                if let RecordedEvent::Stroke {
                    brush, diameter, ..
                } = &events[index]
                {
                    stroke["brush"] = json!(brush);
                    stroke["diameter"] = json!(diameter);
                }
                if samples {
                    stroke["samples"] = json!(mark.samples);
                }
                stroke
            })
            .collect();
        Ok(json!({"strokes": strokes, "revision": self.revision}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events() -> Vec<RecordedEvent> {
        let stroke = |id: &str, group: &str, surface: &str, y: f32| {
            json!({"type": "stroke", "id": id, "group": group, "surface": surface,
                "brush": "round", "diameter": 10, "samples": [
                    {"x": 0, "y": y, "pressure": 1, "timestamp_ms": 0},
                    {"x": 100, "y": y, "pressure": 1, "timestamp_ms": 50}]})
        };
        serde_json::from_value(json!([
            stroke("mix", "tail", "palette", 5.),
            stroke("a", "tail", "canvas", 0.),
            stroke("b", "tail", "canvas", 20.),
            stroke("c", "body", "canvas", 40.),
        ]))
        .unwrap()
    }

    fn change(
        events: &mut Vec<RecordedEvent>,
        changes: Value,
    ) -> Result<(usize, Vec<String>), String> {
        let changes: Vec<StrokeChange> =
            serde_json::from_value(changes).map_err(|err| err.to_string())?;
        apply_all(events, &changes)
    }

    fn at(events: &[RecordedEvent], index: usize) -> Vec<[f32; 2]> {
        mark(&events[index])
            .unwrap()
            .samples
            .iter()
            .map(|sample| [sample.x.round(), sample.y.round()])
            .collect()
    }

    #[test]
    fn group_changes_leave_other_strokes_and_the_palette_alone() {
        let mut changed = events();
        let turn = json!([{"do": "move", "group": "tail", "rotate_deg": 90, "pivot": [0, 0]}]);
        let (first, ids) = change(&mut changed, turn).unwrap();
        assert_eq!((first, ids), (1, vec!["a".to_owned(), "b".to_owned()]));
        assert_eq!(at(&changed, 1), [[0., 0.], [0., 100.]]);
        assert_eq!(at(&changed, 2), [[-20., 0.], [-20., 100.]]);
        for index in [0, 3] {
            assert_eq!(at(&changed, index), at(&events(), index));
        }
    }

    #[test]
    fn bending_moves_the_path_near_the_pull_only() {
        let mut changed = events();
        let bend = json!([{"do": "bend", "group": "tail", "at": [100, 0], "dy": 30, "reach": 50}]);
        change(&mut changed, bend).unwrap();
        let path = at(&changed, 1);
        assert_eq!(path[0], [0., 0.]);
        assert_eq!(*path.last().unwrap(), [100., 30.]);
        assert!(path.len() > 4, "a bend needs points between the ends");
        assert!(path.iter().all(|[x, y]| *x > 50. || *y == 0.));
        let neighbor = at(&changed, 2).last().unwrap()[1];
        assert!(neighbor > 20. && neighbor < 50.);
    }

    #[test]
    fn a_bad_change_names_itself() {
        let mut changed = events();
        for (bad, reason) in [
            (json!({"do": "move", "group": "wing"}), "read_strokes"),
            (json!({"do": "delete"}), "either id, ids or group"),
            (
                json!({"do": "path", "group": "tail", "samples": []}),
                "one stroke",
            ),
        ] {
            let error = change(&mut changed, json!([{"do": "delete", "id": "c"}, bad]));
            let error = error.unwrap_err();
            assert!(
                error.contains("changes[1]") && error.contains(reason),
                "{error}"
            );
            changed = events();
        }
        let typo = json!([{"do": "move", "id": "a", "rotate": 5}]);
        assert!(change(&mut changed, typo)
            .unwrap_err()
            .contains("unknown field"));
    }
}
