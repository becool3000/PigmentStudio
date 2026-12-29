//! Changes finished strokes for agents: move, bend, redraw, restyle or delete them,
//! alone or as a group. One request repaints once and undoes in one step.

use super::ServeSession;
use crate::recording::{BrushKind, RecordedEvent, RecordedSample, Recording, StrokeEdit};
use crate::stroke_move::bent_around;
use crate::stroke_parts::{bounds, mostly_inside, Transform};
use egui::{Pos2, Vec2};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const MAX_UNDO: usize = 16;
const MAX_CHANGES: usize = 64;
const MAX_PATH_SAMPLES: usize = 8192;
const LONGEST_PATH: f32 = 32_768.;
const FARTHEST: f32 = 16_384.;

/// Names strokes. A group covers its canvas strokes only.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Target {
    pub id: Option<String>,
    pub ids: Vec<String>,
    pub group: Option<String>,
    /// Places in the recording, as `read_strokes` reports them.
    pub indexes: Vec<usize>,
    /// Canvas strokes that lie at least half inside this closed outline.
    pub inside: Vec<[f32; 2]>,
    /// The strokes that the person selected in the workbench.
    pub selected: bool,
}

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
                #[serde(default)]
                indexes: Vec<usize>,
                #[serde(default)]
                inside: Vec<[f32; 2]>,
                #[serde(default)]
                selected: bool,
                $($(#[$field_doc])* $field: $kind,)*
            },)*
        }

        impl StrokeChange {
            fn target(&self) -> Target {
                match self {
                    $(Self::$name { id, ids, group, indexes, inside, selected, .. } => Target {
                        id: id.clone(),
                        ids: ids.clone(),
                        group: group.clone(),
                        indexes: indexes.clone(),
                        inside: inside.clone(),
                        selected: *selected,
                    },)*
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
    target: &Target,
    selected: &[usize],
) -> Result<Vec<usize>, String> {
    let ids: Vec<_> = target.id.iter().chain(&target.ids).collect();
    let ways = [
        !ids.is_empty(),
        target.group.is_some(),
        !target.indexes.is_empty(),
        !target.inside.is_empty(),
        target.selected,
    ];
    if ways.iter().filter(|used| **used).count() != 1 {
        return Err(
            "Name the strokes with one of id, ids, group, indexes, inside or selected.".into(),
        );
    }
    let marks = || {
        events
            .iter()
            .enumerate()
            .filter_map(|(index, event)| Some((index, mark(event)?)))
    };
    let mut found: Vec<usize> = if let Some(group) = &target.group {
        marks()
            .filter(|(_, mark)| mark.on_canvas && mark.group == Some(group))
            .map(|(index, _)| index)
            .collect()
    } else if target.selected {
        let still_there = |index: &&usize| events.get(**index).and_then(mark).is_some();
        let selected: Vec<_> = selected.iter().filter(still_there).copied().collect();
        if selected.is_empty() {
            return Err(
                "No stroke is selected. Ask the person to turn on Move stroke in Studio and \
                 click one."
                    .into(),
            );
        }
        selected
    } else if !target.inside.is_empty() {
        if target.inside.len() < 3 || !target.inside.as_flattened().iter().all(|n| n.is_finite()) {
            return Err("inside needs at least 3 points [x, y].".into());
        }
        let outline: Vec<_> = target.inside.iter().copied().map(Pos2::from).collect();
        let found: Vec<_> = marks()
            .filter(|(_, mark)| mark.on_canvas && mostly_inside(mark.samples, &outline))
            .map(|(index, _)| index)
            .collect();
        if found.is_empty() {
            return Err("No canvas strokes lie mostly inside that outline.".into());
        }
        found
    } else if ids.is_empty() {
        for index in &target.indexes {
            if events.get(*index).and_then(mark).is_none() {
                return Err(format!("There is no stroke at index {index}."));
            }
        }
        target.indexes.clone()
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
            target.group.as_deref().unwrap_or_default()
        ));
    }
    found.sort_unstable();
    found.dedup();
    Ok(found)
}

/// Keeps a change from asking for more paint than the graphics card can lay down.
pub(crate) fn check_size(event: &RecordedEvent) -> Result<(), String> {
    let samples = mark(event).map_or(&[][..], |mark| mark.samples);
    if samples
        .iter()
        .any(|sample| sample.x.abs().max(sample.y.abs()) > FARTHEST)
    {
        return Err(format!("Keep strokes within {FARTHEST} px of the corner."));
    }
    let length: f32 = samples
        .windows(2)
        .map(|pair| (pair[0].x - pair[1].x).hypot(pair[0].y - pair[1].y))
        .sum();
    if length > LONGEST_PATH {
        return Err(format!("A stroke can be at most {LONGEST_PATH} px long."));
    }
    match event {
        RecordedEvent::Stroke { diameter, .. } if !(1.0..=512.0).contains(diameter) => {
            Err("Stroke diameter must be 1 to 512 px.".into())
        }
        _ => Ok(()),
    }
}

fn apply(
    events: &mut [RecordedEvent],
    change: &StrokeChange,
    selected: &[usize],
) -> Result<Vec<usize>, String> {
    let targets = find(events, &change.target(), selected)?;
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
            let transform = Transform {
                pivot,
                turn_deg: *rotate_deg,
                scale: *scale,
                by: Vec2::new(*dx, *dy),
            };
            for &index in &targets {
                transform.apply(&mut events[index]);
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
            // The event stays without a path, so later ones keep their places.
            for &index in &targets {
                samples_mut(&mut events[index])
                    .expect("targets have samples")
                    .clear();
                match &mut events[index] {
                    RecordedEvent::Stroke { id, .. } | RecordedEvent::Splatter { id, .. } => {
                        *id = None
                    }
                    _ => {}
                }
            }
        }
    }
    for &index in &targets {
        check_size(&events[index])?;
    }
    Ok(targets)
}

/// Applies every change, or fails. Returns the places of the changed events in order.
pub(crate) fn apply_all(
    events: &mut [RecordedEvent],
    changes: &[StrokeChange],
    selected: &[usize],
) -> Result<Vec<usize>, String> {
    if changes.is_empty() || changes.len() > MAX_CHANGES {
        return Err(format!("Send 1 to {MAX_CHANGES} changes."));
    }
    let mut changed = BTreeSet::new();
    for (number, change) in changes.iter().enumerate() {
        let targets = apply(events, change, selected)
            .map_err(|err| format!("changes[{number}]: {err} Nothing was changed."))?;
        changed.extend(targets);
    }
    Ok(changed.into_iter().collect())
}

/// Names the changed strokes in a reply, with the ids they had before.
pub(crate) fn changed_strokes(before: &[RecordedEvent], indexes: &[usize]) -> Value {
    let id = |index: &usize| before.get(*index).and_then(mark).and_then(|mark| mark.id);
    json!(indexes
        .iter()
        .map(|index| json!({"index": index, "id": id(index)}))
        .collect::<Vec<_>>())
}

/// Describes strokes, or lists the groups when none are named.
pub(crate) fn read(
    events: &[RecordedEvent],
    target: &Target,
    selected: &[usize],
    with_samples: bool,
) -> Result<Value, String> {
    let rect = |bounds: egui::Rect| {
        [bounds.min.x, bounds.min.y, bounds.width(), bounds.height()].map(f32::round)
    };
    let names_none = target.id.is_none()
        && target.ids.is_empty()
        && target.group.is_none()
        && target.indexes.is_empty()
        && target.inside.is_empty()
        && !target.selected;
    if names_none {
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
        return Ok(json!({
            "groups": groups, "ungrouped_strokes": ungrouped, "selected_indexes": selected,
        }));
    }
    let strokes: Vec<_> = find(events, target, selected)?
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
            if with_samples {
                stroke["samples"] = json!(mark.samples);
            }
            stroke
        })
        .collect();
    Ok(json!({"strokes": strokes}))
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
        let mut changed = Value::Null;
        let from = self.change_recording(|recording| {
            let before = recording.events.clone();
            let indexes = apply_all(&mut recording.events, changes, &[])?;
            changed = changed_strokes(&before, &indexes);
            Ok(indexes[0])
        })?;
        Ok(json!({
            "changed": changed,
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
        // Appending a label doesn't invalidate any existing paint or checkpoint.
        let repaint = if from == before.len() && self.applied_len == from {
            if let Some(ink) = self.ink.take() {
                self.paint.resume_ink(&self.queue, ink);
            }
            self.advance_to_end()
        } else {
            self.replay_from(from)
        };
        if let Err(err) = repaint {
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

    fn change(events: &mut [RecordedEvent], changes: Value) -> Result<Vec<usize>, String> {
        let changes: Vec<StrokeChange> =
            serde_json::from_value(changes).map_err(|err| err.to_string())?;
        apply_all(events, &changes, &[3])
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
        assert_eq!(change(&mut changed, turn).unwrap(), [1, 2]);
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
    fn strokes_without_an_id_can_be_changed() {
        let mut changed = events();
        let delete =
            json!([{"do": "delete", "selected": true}, {"do": "move", "indexes": [1], "dx": 5}]);
        assert_eq!(change(&mut changed, delete).unwrap(), [1, 3]);
        assert_eq!(changed.len(), 4);
        assert!(mark(&changed[3]).is_none());
        assert_eq!(at(&changed, 1)[0], [5., 0.]);
        let selected = |selected: &[usize]| {
            find(
                &changed,
                &Target {
                    selected: true,
                    ..Default::default()
                },
                selected,
            )
        };
        assert!(selected(&[3]).is_err() && selected(&[]).is_err());
        assert_eq!(selected(&[1, 2, 3]).unwrap(), [1, 2]);
    }

    #[test]
    fn an_outline_can_name_a_new_part() {
        let mut changed = events();
        let around = json!([[-5, 10], [110, 10], [110, 50], [-5, 50]]);
        let changes = json!([
            {"do": "edit", "inside": around, "set_group": "fin"},
            {"do": "edit", "id": "c", "set_group": ""},
            {"do": "move", "group": "fin", "dx": 5},
        ]);
        assert_eq!(change(&mut changed, changes).unwrap(), [2, 3]);
        let group = |index: usize| mark(&changed[index]).unwrap().group.cloned();
        assert_eq!(
            [group(1), group(2), group(3)],
            [Some("tail".into()), Some("fin".into()), None]
        );
        assert_eq!(at(&changed, 2)[0], [5., 20.]);
    }

    #[test]
    fn a_bad_change_names_itself() {
        let mut changed = events();
        for (bad, reason) in [
            (json!({"do": "move", "group": "wing"}), "read_strokes"),
            (json!({"do": "delete"}), "one of id, ids"),
            (
                json!({"do": "path", "group": "tail", "samples": []}),
                "one stroke",
            ),
            (
                json!({"do": "move", "id": "a", "scale": 20, "dx": 20000}),
                "within",
            ),
            (json!({"do": "edit", "id": "a", "diameter": 900}), "512"),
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
