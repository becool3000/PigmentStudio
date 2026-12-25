//! The camera of a film: where it looks, how close it is and how much it shakes.
//!
//! The camera moves in front of the plates like a real one. Every plate has a distance. At
//! distance 1 a plate follows the camera exactly. A plate twice as far away moves half as
//! much, and a nearer one rushes past.

use crate::{gpu::CanvasDims, in_betweens::Ease};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MOST_KEYS: usize = 200;
const LAST_FRAME: u32 = 10_000;
/// Enlarging never leaves out paint, so nothing flickers. That is why there is no zooming out.
pub const ZOOM: std::ops::RangeInclusive<f32> = 1.0..=4.0;
const MOST_SHAKE: f32 = 200.;
const DISTANCE: std::ops::RangeInclusive<f32> = 0.1..=100.;
/// The camera is about to pass a plate that is enlarged this much.
const LARGEST: f32 = 12.;
const SHAKES_IN_A_SECOND: f32 = 8.;

/// Where the camera is at one frame, counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Key {
    pub frame: u32,
    /// The point in the middle of the picture, in canvas pixels at distance 1.
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    /// How far the picture jumps at most, in pixels.
    #[serde(default)]
    pub shake: f32,
    /// How the camera gets here from the key before.
    #[serde(default)]
    pub ease: Ease,
}

/// A key as an agent sends it. What is left out stays as in the key before.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeyRequest {
    pub frame: u32,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub zoom: Option<f32>,
    pub shake: Option<f32>,
    #[serde(default)]
    pub ease: Ease,
}

impl From<Key> for KeyRequest {
    fn from(key: Key) -> Self {
        Self {
            frame: key.frame,
            x: Some(key.x),
            y: Some(key.y),
            zoom: Some(key.zoom),
            shake: Some(key.shake),
            ease: key.ease,
        }
    }
}

/// The keys in the order of the film. Without any, the picture shows as it was painted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Camera {
    keys: Vec<Key>,
}

/// What the camera sees in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// The point it looks at, from the middle of the canvas.
    at: [f32; 2],
    zoom: f32,
    jolt: [f32; 2],
}

/// How a plate lies in the picture: `from` on the plate shows at `to`, enlarged by `scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub scale: f32,
}

pub fn check_distance(distance: f32) -> Result<f32, String> {
    if DISTANCE.contains(&distance) {
        Ok(distance)
    } else {
        Err("distance has to be from 0.1 (near) to 100 (far away). 1 follows the camera.".into())
    }
}

fn middle(dims: CanvasDims) -> [f32; 2] {
    [dims.width as f32 / 2., dims.height as f32 / 2.]
}

impl Camera {
    pub fn new(requests: Vec<KeyRequest>, dims: CanvasDims) -> Result<Self, String> {
        let [x, y] = middle(dims);
        let mut last = (x, y, 1., 0.);
        let mut requests = requests;
        requests.sort_by_key(|key| key.frame);
        let keys = requests
            .into_iter()
            .map(|key| {
                last = (
                    key.x.unwrap_or(last.0),
                    key.y.unwrap_or(last.1),
                    key.zoom.unwrap_or(last.2),
                    key.shake.unwrap_or(last.3),
                );
                let (x, y, zoom, shake) = last;
                Key {
                    frame: key.frame,
                    x,
                    y,
                    zoom,
                    shake,
                    ease: key.ease,
                }
            })
            .collect();
        let camera = Self { keys };
        camera.check(dims)?;
        Ok(camera)
    }

    pub fn check(&self, dims: CanvasDims) -> Result<(), String> {
        if self.keys.len() > MOST_KEYS {
            return Err(format!("A film has at most {MOST_KEYS} camera keys."));
        }
        for pair in self.keys.windows(2) {
            if pair[0].frame >= pair[1].frame {
                return Err(format!(
                    "Frame {} has two camera keys. Each needs a frame of its own.",
                    pair[1].frame
                ));
            }
        }
        for key in &self.keys {
            if !(1..=LAST_FRAME).contains(&key.frame) {
                return Err(format!(
                    "A camera key needs a frame from 1 to {LAST_FRAME}."
                ));
            }
            if !ZOOM.contains(&key.zoom) {
                return Err(format!(
                    "zoom has to be from {} to {}. To pull back, start closer.",
                    ZOOM.start(),
                    ZOOM.end()
                ));
            }
            let inside = (0. ..=dims.width as f32).contains(&key.x)
                && (0. ..=dims.height as f32).contains(&key.y);
            if !inside {
                return Err("x and y have to be on the canvas.".into());
            }
            if !(0. ..=MOST_SHAKE).contains(&key.shake) {
                return Err(format!("shake has to be from 0 to {MOST_SHAKE} pixels."));
            }
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn keys(&self) -> &[Key] {
        &self.keys
    }

    /// The frames that the camera needs.
    pub fn length(&self) -> u32 {
        self.keys.last().map_or(1, |key| key.frame)
    }

    /// The key for a frame counted from 0, as if one was there. `None` without any keys.
    pub fn at(&self, frame: u32) -> Option<Key> {
        let frame = frame + 1;
        let next = self.keys.partition_point(|key| key.frame <= frame);
        let Some(before) = next.checked_sub(1).map(|before| self.keys[before]) else {
            return self.keys.first().map(|key| Key { frame, ..*key });
        };
        let Some(after) = self.keys.get(next) else {
            return Some(Key { frame, ..before });
        };
        let share = (frame - before.frame) as f32 / (after.frame - before.frame) as f32;
        let share = after.ease.at(share);
        let mix = |a: f32, b: f32| a + (b - a) * share;
        // The camera flies on a straight line, and what it looks at grows evenly.
        let (near, far) = (1. / after.zoom, 1. / before.zoom);
        let away = far * (near / far).powf(share);
        let along = if (near - far).abs() < 1e-6 {
            share
        } else {
            (away - far) / (near - far)
        };
        Some(Key {
            frame,
            x: before.x + (after.x - before.x) * along,
            y: before.y + (after.y - before.y) * along,
            zoom: 1. / away,
            shake: mix(before.shake, after.shake),
            ease: after.ease,
        })
    }

    /// What the camera sees in a frame counted from 0.
    pub fn pose(&self, frame: u32, fps: u32, dims: CanvasDims) -> Option<Pose> {
        let key = self.at(frame)?;
        let [x, y] = middle(dims);
        let time = frame as f32 / fps as f32 * SHAKES_IN_A_SECOND;
        Some(Pose {
            at: [key.x - x, key.y - y],
            zoom: key.zoom,
            jolt: [jolt(time, 1) * key.shake, jolt(time, 2) * key.shake],
        })
    }

    /// The keys, and what a person should know about them.
    pub fn describe(&self, frames: u32, fps: u32, dims: CanvasDims, board: f32) -> Value {
        let mut worst: Option<(u32, f32)> = None;
        for frame in 0..frames {
            let place = (self.pose(frame, fps, dims)).and_then(|pose| pose.place(board, dims));
            let past = place.map_or(0., |place| place.past_the_edge(dims));
            if past > 0.5 && worst.is_none_or(|(_, most)| past > most) {
                worst = Some((frame + 1, past));
            }
        }
        let mut reply = json!({ "keys": self.keys });
        if let Some((frame, pixels)) = worst {
            reply["past_the_edge"] = json!({
                "frame": frame, "pixels": pixels.ceil(),
                "help": "The picture shows more than the board has. Its edge is stretched \
                         there. Zoom in more or move less.",
            });
        }
        reply
    }
}

/// Smooth noise between -1 and 1 that is the same every time.
fn jolt(time: f32, axis: u32) -> f32 {
    let noise = |time: f32, seed: u32| {
        let at = |step: u32| {
            let mut hash = step.wrapping_mul(0x9e37_79b9) ^ seed.wrapping_mul(0x85eb_ca6b);
            hash = (hash ^ (hash >> 15)).wrapping_mul(0x2c1b_3c6d);
            hash = (hash ^ (hash >> 12)).wrapping_mul(0x297a_2d39);
            hash ^= hash >> 15;
            (hash & 0xffff) as f32 / 32767.5 - 1.
        };
        let step = time.floor();
        let share = Ease::Both.at(time - step);
        at(step as u32) * (1. - share) + at(step as u32 + 1) * share
    };
    0.7 * noise(time, axis) + 0.3 * noise(time * 2.3, axis + 10)
}

impl Pose {
    /// The picture shows as it was painted, however far away the plates are.
    pub fn is_still(&self) -> bool {
        self.at == [0., 0.] && self.zoom == 1. && self.jolt == [0., 0.]
    }

    /// Where a plate shows. `None` once the camera is past it.
    pub fn place(&self, distance: f32, dims: CanvasDims) -> Option<Place> {
        let left = distance - 1. + 1. / self.zoom;
        let scale = distance / left;
        if left <= 0. || scale > LARGEST {
            return None;
        }
        let middle = middle(dims);
        Some(Place {
            from: [0, 1].map(|axis| middle[axis] + self.at[axis] / distance),
            to: [0, 1].map(|axis| middle[axis] + self.jolt[axis]),
            scale,
        })
    }
}

impl Place {
    /// The part of the picture that shows `bounds` of the plate: left, top, width and height.
    pub fn shown(&self, bounds: [i32; 4], dims: CanvasDims) -> Option<[u32; 4]> {
        let [left, top, width, height] = bounds.map(|value| value as f32);
        // Two more pixels, because each pixel blends with its neighbors.
        let along = |axis: usize, start: f32, length: f32, size: u32| {
            let to = |at: f32| (at - self.from[axis]) * self.scale + self.to[axis];
            let end = to(start + length + 2.).ceil().min(size as f32);
            let start = to(start - 2.).floor().max(0.);
            (start < end).then_some((start as u32, (end - start) as u32))
        };
        let (x, width) = along(0, left, width, dims.width)?;
        let (y, height) = along(1, top, height, dims.height)?;
        Some([x, y, width, height])
    }

    /// How many pixels of the picture lie outside of the plate.
    fn past_the_edge(&self, dims: CanvasDims) -> f32 {
        let past = |axis: usize, size: u32| {
            let size = size as f32;
            let on_plate = |at: f32| self.from[axis] + (at - self.to[axis]) / self.scale;
            (-on_plate(0.)).max(on_plate(size) - size) * self.scale
        };
        past(0, dims.width).max(past(1, dims.height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIMS: CanvasDims = CanvasDims {
        width: 200,
        height: 100,
    };

    fn camera(keys: Value) -> Result<Camera, String> {
        Camera::new(serde_json::from_value(keys).unwrap(), DIMS)
    }

    /// Where a point of a plate shows in the picture.
    fn seen(camera: &Camera, frame: u32, distance: f32, point: [f32; 2]) -> [f32; 2] {
        let place = camera.pose(frame, 24, DIMS).unwrap().place(distance, DIMS);
        let place = place.unwrap();
        [0, 1].map(|axis| (point[axis] - place.from[axis]) * place.scale + place.to[axis])
    }

    fn close(a: [f32; 2], b: [f32; 2]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01)
    }

    #[test]
    fn a_push_ends_on_its_point_and_far_plates_follow_less() {
        let push = camera(json!([
            {"frame": 1}, {"frame": 25, "x": 120, "y": 40, "zoom": 2.0}
        ]))
        .unwrap();
        assert_eq!(push.length(), 25);
        // Nothing moves in the first frame, however far away it is.
        assert!(push.pose(0, 24, DIMS).unwrap().is_still());
        assert!(!push.pose(1, 24, DIMS).unwrap().is_still());
        for distance in [0.6, 1., 5.] {
            assert!(close(seen(&push, 0, distance, [7., 90.]), [7., 90.]));
        }
        assert!(close(seen(&push, 24, 1., [120., 40.]), [100., 50.]));
        assert!(close(seen(&push, 24, 1., [130., 40.]), [120., 50.]));
        let grown = |distance| {
            seen(&push, 24, distance, [110., 0.])[0] - seen(&push, 24, distance, [100., 0.])[0]
        };
        assert!(grown(0.6) > 20.1 && grown(4.) < 11.5 && grown(4.) > 10.);
        // The last pose stays. Past a plate the camera doesn't see it.
        assert_eq!(push.pose(24, 24, DIMS), push.pose(400, 24, DIMS));
        assert_eq!(push.pose(24, 24, DIMS).unwrap().place(0.5, DIMS), None);
    }

    #[test]
    fn the_camera_flies_straight_and_keeps_its_ease() {
        let keys = |ease| {
            camera(json!([{"frame": 1}, {"frame": 5, "x": 140, "zoom": 2.0, "ease": ease}]))
                .unwrap()
        };
        let even = keys("even");
        let zooms: Vec<_> = (0..5).map(|frame| even.at(frame).unwrap().zoom).collect();
        for pair in zooms.windows(2) {
            assert!((pair[1] / pair[0] - 2f32.powf(0.25)).abs() < 1e-4);
        }
        // The point that stays in place during the flight is the same in every frame.
        let still = |frame| {
            let place = even.pose(frame, 24, DIMS).unwrap().place(1., DIMS).unwrap();
            (place.from[0] * place.scale - place.to[0]) / (place.scale - 1.)
        };
        assert!((still(1) - still(4)).abs() < 0.05);
        assert!(keys("speed_up").at(1).unwrap().zoom < zooms[1]);
        assert!(keys("slow_down").at(1).unwrap().zoom > zooms[1]);
    }

    #[test]
    fn a_shake_moves_everything_together_and_repeats_exactly() {
        let shaken = camera(json!([{"frame": 1, "shake": 6, "zoom": 1.2}])).unwrap();
        let jolts: Vec<_> = (0..48)
            .map(|frame| shaken.pose(frame, 24, DIMS).unwrap().jolt)
            .collect();
        assert!(jolts.iter().flatten().all(|by| by.abs() <= 6.));
        assert!(jolts.iter().any(|by| by[0].abs() > 2.) && jolts.iter().any(|by| by[1] < -1.));
        let again = shaken.pose(7, 24, DIMS).unwrap();
        assert_eq!(again.jolt, jolts[7]);
        let to = |distance| again.place(distance, DIMS).unwrap().to;
        assert_eq!(to(1.), to(9.));
    }

    #[test]
    fn looking_past_the_board_is_reported() {
        let past = |keys, board| {
            let reply = camera(keys).unwrap().describe(48, 24, DIMS, board);
            reply["past_the_edge"]["pixels"].as_f64()
        };
        let pan = json!([{"frame": 1}, {"frame": 48, "x": 120}]);
        assert_eq!(past(pan.clone(), 1.), Some(20.));
        assert_eq!(past(pan, 4.), Some(5.));
        assert_eq!(past(json!([{"frame": 1, "zoom": 1.5, "x": 120}]), 1.), None);
    }

    #[test]
    fn left_out_values_stay_and_nonsense_is_refused() {
        let kept = camera(json!([
            {"frame": 30, "shake": 4}, {"frame": 1, "x": 80, "zoom": 1.5}
        ]))
        .unwrap();
        let last = kept.keys()[1];
        assert_eq!((last.x, last.y, last.zoom, last.shake), (80., 50., 1.5, 4.));
        for bad in [
            json!([{"frame": 0}]),
            json!([{"frame": 3}, {"frame": 3}]),
            json!([{"frame": 1, "zoom": 0.5}]),
            json!([{"frame": 1, "x": 900}]),
            json!([{"frame": 1, "shake": -1}]),
        ] {
            assert!(camera(bad).is_err());
        }
        assert!(check_distance(f32::NAN).is_err() && check_distance(3.).is_ok());
    }
}
