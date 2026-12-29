//! A browser prototype: one canvas, the oil brushes and pen pressure.
//!
//! The paint code is the desktop's own. The modules below are compiled from `src/`, so both
//! versions run the same strokes and the same shaders.
#![cfg(target_arch = "wasm32")]
// The desktop uses the rest of the shared modules.
#![allow(dead_code)]

#[path = "../../../src/cabinet.rs"]
mod cabinet;
#[path = "../../../src/gpu.rs"]
mod gpu;
#[path = "../../../src/lens.rs"]
mod lens;
#[path = "../../../src/pigment.rs"]
mod pigment;
#[path = "../../../src/shader_progress.rs"]
mod shader_progress;
#[path = "../../../src/splatter.rs"]
mod splatter;
#[path = "../../../src/stroke.rs"]
mod stroke;
#[path = "../../../src/workbench.rs"]
mod workbench;

/// Films and their camera stay on the desktop. `gpu.rs` and `lens.rs` only name this type.
mod camera {
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Place {
        pub from: [f32; 2],
        pub to: [f32; 2],
        pub scale: f32,
    }
}

/// The browser renders no light orbits, so `gpu.rs` reserves no uniforms for them.
mod gif_export {
    pub const ORBIT_FRAMES: usize = 0;
}

mod painter;
mod screen;
