use crate::gpu::{self, Brush, BrushService, Command, Surface, BRUSH_COUNT};
use crate::stroke::{Sample, Source, Stroke};
use std::collections::VecDeque;

pub const CUSTOM_JAR_COUNT: usize = 64;
pub const MAX_UNDO: usize = 64;

#[derive(Clone, Copy)]
pub struct Session {
    pub loads: [f32; BRUSH_COUNT],
    pub jars: [bool; CUSTOM_JAR_COUNT],
    pub auto_flow: [bool; BRUSH_COUNT],
    pub feed_ready: [bool; BRUSH_COUNT],
}

impl Default for Session {
    fn default() -> Self {
        Self {
            loads: [0.0; BRUSH_COUNT],
            jars: [false; CUSTOM_JAR_COUNT],
            auto_flow: [false; BRUSH_COUNT],
            feed_ready: [false; BRUSH_COUNT],
        }
    }
}

pub struct Workbench {
    pub session: Session,
    pub history: VecDeque<Session>,
    pub sizes: [f32; 2],
    pub angle: f32,
    pub sampling: bool,
    pub guide: Option<usize>,
    pub exercise: bool,
    pub zorn_exercise: bool,
    pub lighting: crate::gpu::Lighting,
}

impl Default for Workbench {
    fn default() -> Self {
        Self {
            session: Session::default(),
            history: VecDeque::new(),
            sizes: [64., 64.],
            angle: 0.,
            sampling: false,
            guide: None,
            exercise: false,
            zorn_exercise: false,
            lighting: crate::gpu::Lighting::default(),
        }
    }
}

impl Session {
    pub fn free_jar(&self) -> Option<usize> {
        self.jars.iter().position(|full| !full)
    }
    pub fn fill_jar(&mut self, slot: usize, surface: Surface, point: [u32; 2]) -> Command {
        self.jars[slot] = true;
        Command::SaveSwatch(slot, surface, point)
    }
    pub fn empty_jar(&mut self, slot: usize) -> Command {
        self.jars[slot] = false;
        Command::RemoveSwatch(slot)
    }
    pub fn dip(
        &mut self,
        brush: Brush,
        service: BrushService,
        material: Option<[f32; 2]>,
    ) -> Command {
        let i = brush.index();
        let split = matches!(
            service,
            BrushService::DipRackLane(..)
                | BrushService::DipCustomLane(..)
                | BrushService::DipMetal(_, Some(_))
        );
        let dose = if split { 0.25 / 3. } else { 0.25 };
        self.loads[i] = if self.auto_flow[i] {
            1.
        } else {
            (self.loads[i] + dose).min(1.)
        };
        self.feed_ready[i] = true;
        match material {
            Some(m) => Command::ServiceMaterial(brush, service, m),
            None => Command::Service(brush, service),
        }
    }
    pub fn clean(&mut self, brush: Brush) -> Command {
        self.loads[brush.index()] = 0.;
        Command::Service(brush, BrushService::Wipe(0.))
    }
    pub fn reconcile(&mut self, bytes: &[u8]) {
        for brush in Brush::ALL {
            let lanes = brush.load_lanes();
            let stride = gpu::PIGMENT_BYTES;
            let mass: f32 = bytes[lanes.start as usize * stride..lanes.end as usize * stride]
                .chunks_exact(stride)
                .flat_map(|p| p[..32].chunks_exact(4))
                .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                .sum();
            self.loads[brush.index()] = (mass / gpu::BRUSH_CAPACITY).clamp(0., 1.);
        }
    }
}

impl Workbench {
    pub fn remember(&mut self, limit: usize, commands: &mut Vec<Command>) {
        if self.history.len() == limit {
            self.history.pop_front();
        }
        self.snapshot();
        commands.push(Command::Snapshot);
    }

    pub fn consume(&mut self, brush: Brush, surface: Surface, count: usize, pressure: f32) {
        if surface == Surface::Palette || self.session.auto_flow[brush.index()] {
            return;
        }
        let size = (self.sizes[brush.size_index()] / 64.).clamp(0.4, 2.);
        let used = (0.0008 * size * pressure).min(0.002) * count as f32;
        let load = &mut self.session.loads[brush.index()];
        *load = (*load - used).max(0.);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_oil(
        &mut self,
        brush: Brush,
        source: Source,
        surface: Surface,
        sample: Sample,
        follow: bool,
        tile: bool,
        dims: gpu::CanvasDims,
        commands: &mut Vec<Command>,
    ) -> Stroke {
        self.consume(brush, surface, 1, sample.pressure);
        Stroke::start_full_dims(
            source,
            sample,
            self.sizes[brush.size_index()],
            surface,
            brush,
            self.angle.to_radians(),
            follow && surface == Surface::Canvas,
            self.session.loads[brush.index()],
            tile,
            true,
            dims,
            commands,
        )
    }

    pub fn finish_oil(&mut self, brush: Brush, stroke: Stroke, commands: &mut Vec<Command>) {
        let surface = stroke.surface;
        let before = commands.len();
        stroke.finish(commands);
        self.consume(brush, surface, commands.len() - before, 1.);
    }

    pub fn snapshot(&mut self) {
        if self.history.len() == MAX_UNDO {
            self.history.pop_front();
        }
        self.history.push_back(self.session);
    }

    pub fn undo(&mut self) -> bool {
        let Some(session) = self.history.pop_back() else {
            return false;
        };
        self.session = session;
        true
    }
}

pub struct PigmentEntry {
    pub code: &'static str,
    pub character: &'static str,
    pub use_case: &'static str,
    pub prompt: &'static str,
    pub mix: [u32; 4],
    pub source: &'static str,
}

const OIL_COLORS: &str = "https://gamblincolors.com/oil-painting/color/artist-grade-oil-colors/";

pub const GUIDE: [PigmentEntry; 6] = [
    PigmentEntry {
        code: "PY74 · Hansa Yellow Medium reference",
        character: "A semi-transparent yellow with strong coloring power in mixtures.",
        use_case: "Use it for warm light or mix it into blue for greens.",
        prompt: "Work a tiny amount of Phthalo Blue into a dab of yellow. Add more blue in stages.",
        mix: [1, 2, 0, 0],
        source: OIL_COLORS,
    },
    PigmentEntry {
        code: "PB15:2 · Phthalo Blue reference",
        character: "A transparent blue with high tinting strength. A little goes a long way.",
        use_case: "Use it for vivid greens and cool blue tints.",
        prompt:
            "Use the tip of a clean brush to add a small amount to white and see how far it goes.",
        mix: [2, 4, 0, 0],
        source: "https://gamblincolors.com/phthalo-blue-6/",
    },
    PigmentEntry {
        code: "PR122 · Quinacridone Magenta reference",
        character: "A semi-transparent, cool red with strong tinting power.",
        use_case: "Mix violet with Ultramarine or add white for a pink tint.",
        prompt:
            "Pull a little magenta into Ultramarine and compare the violet with the original blue.",
        mix: [3, 5, 0, 0],
        source: OIL_COLORS,
    },
    PigmentEntry {
        code: "PW6 · Titanium White reference",
        character: "An opaque white with strong tinting power.",
        use_case: "Lighten a mixture or paint a covering highlight.",
        prompt:
            "Add white to a little Burnt Sienna, then compare the tint to the unmixed earth color.",
        mix: [4, 6, 0, 0],
        source: OIL_COLORS,
    },
    PigmentEntry {
        code: "PB29 · Ultramarine Blue reference",
        character: "A transparent, violet-leaning blue with moderate tinting strength.",
        use_case: "Use it for thin glazes or mix it with Burnt Sienna for muted shadows.",
        prompt: "Mix a blue-gray, then add another touch of Burnt Sienna and see how it warms.",
        mix: [5, 6, 0, 0],
        source: "https://gamblincolors.com/ultramarine-blue/",
    },
    PigmentEntry {
        code: "PBr7 · Burnt Sienna reference",
        character: "A warm, transparent earth brown with moderate tinting power.",
        use_case: "Use it for warm underpainting and for muting blues in shadows.",
        prompt:
            "Mix a little Ultramarine in, then compare the neutral with a tint of the plain brown.",
        mix: [6, 5, 4, 0],
        source: OIL_COLORS,
    },
];
