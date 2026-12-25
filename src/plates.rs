//! Glass plates: sheets of paint that lie over each other and slide on their own.
//!
//! A plate keeps every coat as a separate film of wet paint. Laying the films over each
//! other from the back, and drying in between, runs the same optics as painting them in
//! place. The colors stay right when something moves behind a thin coat.
//!
//! Only tests use plates so far.
#![cfg_attr(not(test), allow(dead_code))]

use crate::gpu::{CanvasDims, Command, Film, Surface};
use std::sync::Arc;

pub struct Plate {
    /// The oldest coat first.
    pub coats: Vec<Arc<Film>>,
    /// How far the glass slid, in canvas pixels.
    pub offset: [i32; 2],
}

/// Shows the plates on a canvas, starting from the one at the back.
pub fn stack(plates: &[Plate]) -> Vec<Command> {
    let mut commands = vec![Command::Clear(Surface::Canvas)];
    for plate in plates {
        for coat in &plate.coats {
            if commands.len() > 1 {
                commands.push(Command::DryCanvas);
            }
            commands.push(Command::LayFilm(coat.clone(), plate.offset));
        }
    }
    commands
}

/// The part of the canvas that the strokes of a coat can reach. `None` if there are none.
pub fn painted_bounds(commands: &[Command], dims: CanvasDims) -> Option<[u32; 4]> {
    let mut reach = [dims.width, dims.height, 0, 0];
    for command in commands {
        let Command::Dab(dab) = command else { continue };
        let [x, y, width, height] = dab.bounds();
        reach[0] = reach[0].min(x);
        reach[1] = reach[1].min(y);
        // Strokes on the palette lie below the canvas.
        if y < dims.height {
            reach[2] = reach[2].max((x + width).min(dims.width));
            reach[3] = reach[3].max((y + height).min(dims.height));
        }
    }
    let [left, top, right, bottom] = reach;
    (left < right && top < bottom).then(|| [left, top, right - left, bottom - top])
}
