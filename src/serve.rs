use crate::gpu::{self, CanvasDims, Command, ExportKind, PaintGpu, MAX_COMMANDS};
use crate::recording::{
    compile_events_dims, compile_into, equip_cabinet, format_mode_out_path, parse_export_modes,
    render_modes_on_gpu, save_live_project, save_with_plates, BrushKind, LightingConfig,
    RecordedEvent, Recording, ServiceAction, StrokeEdit, SurfaceKind,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

mod agent_events;
mod bulk;
mod checkpoints;
mod diagnostics;
mod gestures;
mod jobs;
mod plate_requests;
mod portrait;
mod procedural;
mod production;
mod recovery;
mod safeguards;
mod streaming;
pub(crate) mod stroke_changes;
mod stroke_report;
pub(crate) mod vision;
mod workspace;

use crate::plates::{DrawingChange, PlateChange, PlateRequest, Plates};
use checkpoints::{Checkpoint, STRIDE};
use stroke_changes::{StrokeChange, StrokeUndo, Target};
use stroke_report::StrokeMark;

const MAX_BATCH_EVENTS: usize = 64;
const MAX_BATCH_SAMPLES: usize = 2048;
const MAX_BATCH_RECEIPTS: usize = 4096;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureSurface {
    #[default]
    Canvas,
    Palette,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureRegion {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

struct BatchReceipt {
    fingerprint: u64,
    name: String,
    committed_revision: u64,
    undone: bool,
}

struct BatchUndo {
    ink: Option<gpu::UnsettledInk>,
    id: String,
    event_index: usize,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ServeRequest {
    ListFonts,
    ListText,
    MeasureText {
        style: Box<crate::lettering::Style>,
    },
    TextToMask {
        style: Box<crate::lettering::Style>,
        out: PathBuf,
    },
    AddText {
        style: Box<crate::lettering::Style>,
        expected_revision: Option<u64>,
    },
    PaintText {
        style: Box<crate::lettering::Style>,
        expected_revision: Option<u64>,
    },
    EditText {
        index: usize,
        style: Box<crate::lettering::Style>,
        expected_revision: Option<u64>,
    },
    DeleteText {
        index: usize,
        expected_revision: Option<u64>,
    },
    Workspace {
        request: Box<workspace::Request>,
    },
    PlanScene {
        paths: Vec<PathBuf>,
        seed: Option<u32>,
        palette_size: Option<usize>,
    },
    InspectFlicker {
        paths: Vec<PathBuf>,
        include: Option<PathBuf>,
        protect: Option<PathBuf>,
        threshold: Option<u8>,
        out: Option<PathBuf>,
    },
    ChangeMix {
        index: usize,
        recipe: [f32; 8],
        expected_revision: Option<u64>,
    },
    SaveRecipe {
        path: PathBuf,
        recipe: procedural::Recipe,
    },
    ListRecipes,
    GetRecipe {
        id: String,
    },
    LoadRecipe {
        path: PathBuf,
    },
    MaterialPresets,
    PlanTarget(production::TargetPlan),
    PlanClip {
        mask: Option<PathBuf>,
        polygon: Option<Vec<[f32; 2]>>,
        protect: Option<PathBuf>,
    },
    InspectDifference {
        path: Option<PathBuf>,
        target: PathBuf,
        threshold: Option<u8>,
        include: Option<PathBuf>,
        protect: Option<PathBuf>,
        out: Option<PathBuf>,
        mask: Option<PathBuf>,
        mode: Option<production::Mode>,
    },
    InspectCoverage {
        path: Option<PathBuf>,
        min_alpha: Option<u8>,
        include: Option<PathBuf>,
        protect: Option<PathBuf>,
        out: Option<PathBuf>,
        mask: Option<PathBuf>,
    },
    InspectTile {
        path: Option<PathBuf>,
        out: Option<PathBuf>,
        mode: Option<production::Mode>,
    },
    InspectScale {
        path: Option<PathBuf>,
        width: u32,
        height: u32,
        out: PathBuf,
        mode: Option<production::Mode>,
    },
    InspectComposite {
        path: Option<PathBuf>,
        width: u32,
        height: u32,
        out: PathBuf,
        background: PathBuf,
        x: Option<u32>,
        y: Option<u32>,
    },
    PlanCorrections {
        mask: PathBuf,
        diameter: u32,
        recipe: [f32; 8],
        spacing: Option<u32>,
        start: Option<usize>,
    },
    Ping,
    WorkflowStart {
        workflow: String,
        out: PathBuf,
    },
    WorkflowResume {
        out: PathBuf,
    },
    WorkflowStatus,
    WorkflowFrame,
    WorkflowCheckpoint {
        stage: String,
        #[serde(default)]
        notes: String,
    },
    WorkflowFinish {
        #[serde(default)]
        mp4: bool,
    },
    #[serde(alias = "load_project")]
    OpenProject {
        path: PathBuf,
    },
    LoadRecording {
        #[serde(default)]
        path: Option<String>,
        #[serde(default)]
        recording: Option<Recording>,
    },
    SaveRecording {
        path: String,
    },
    Apply {
        #[serde(deserialize_with = "agent_events::deserialize")]
        events: Vec<RecordedEvent>,
    },
    BulkApply {
        #[serde(deserialize_with = "agent_events::deserialize")]
        events: Vec<RecordedEvent>,
        #[serde(default)]
        diagnostics: bulk::Diagnostics,
        #[serde(default)]
        profile: bool,
        #[serde(default)]
        checkpoints: bool,
    },
    ApplyBatch {
        id: String,
        name: String,
        expected_revision: u64,
        #[serde(deserialize_with = "agent_events::deserialize")]
        events: Vec<RecordedEvent>,
    },
    UndoBatch {
        expected_revision: u64,
        id: String,
    },
    MoveStroke {
        id: String,
        dx: f32,
        dy: f32,
    },
    EditStroke {
        id: String,
        #[serde(default)]
        diameter: Option<f32>,
        #[serde(default)]
        angle_deg: Option<f32>,
        #[serde(default)]
        pressure_scale: Option<f32>,
        #[serde(default)]
        brush: Option<BrushKind>,
        #[serde(default)]
        group: Option<String>,
    },
    DeleteStroke {
        id: String,
    },
    ReorderStroke {
        id: String,
        #[serde(default)]
        before_id: Option<String>,
    },
    /// Applies all changes, or none, and repaints once.
    ChangeStrokes {
        changes: Vec<StrokeChange>,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    /// Takes back the latest request that changed finished strokes.
    UndoStrokes {
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    /// Lists the glass plates.
    Plates,
    /// Lays a new glass plate over the active one, or over `above`, and paints on it.
    AddPlate {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        above: Option<String>,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    SelectPlate {
        plate: String,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    ChangePlate {
        plate: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        visible: Option<bool>,
        #[serde(default, deserialize_with = "pixel_offset")]
        offset: Option<[i32; 2]>,
        /// How far away the plate is for the camera.
        #[serde(default)]
        distance: Option<f32>,
        #[serde(default)]
        above: Option<String>,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    DeletePlate {
        plate: String,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    /// Brings back the plate or drawing deleted last.
    RestorePlate {
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    /// Adds an empty drawing, or a copy of one, to the film of a plate and paints on it.
    AddDrawing {
        #[serde(default)]
        plate: Option<String>,
        #[serde(default)]
        copy_of: Option<String>,
        #[serde(default)]
        position: Option<usize>,
        #[serde(default)]
        hold: Option<u32>,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    ChangeDrawing {
        drawing: String,
        #[serde(default)]
        hold: Option<u32>,
        #[serde(default, deserialize_with = "pixel_offset")]
        offset: Option<[i32; 2]>,
        #[serde(default)]
        position: Option<usize>,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    DeleteDrawing {
        drawing: String,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    /// Goes to a frame of the film, counted from 1, and paints on `plate` there.
    SelectFrame {
        frame: u32,
        #[serde(default)]
        plate: Option<String>,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    ChangeFilm {
        fps: u32,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    /// Replaces the keys of the camera. An empty list takes it away.
    SetCamera {
        keys: Vec<crate::camera::KeyRequest>,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    ReadStrokes {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        ids: Vec<String>,
        #[serde(default)]
        group: Option<String>,
        #[serde(default)]
        indexes: Vec<usize>,
        /// An outline around strokes.
        #[serde(default)]
        inside: Vec<[f32; 2]>,
        /// The strokes selected in the workbench, for an attached agent.
        #[serde(default)]
        selected: bool,
        #[serde(default)]
        samples: bool,
    },
    StrokesAt {
        x: f32,
        y: f32,
        #[serde(default = "default_radius")]
        radius: f32,
    },
    InspectPixel {
        x: u32,
        y: u32,
    },
    InspectCustomJars,
    PlanMarks {
        #[serde(deserialize_with = "agent_events::deserialize")]
        events: Vec<RecordedEvent>,
    },
    MixPredict {
        recipe: [f32; 8],
        mass: Option<f32>,
        target: Option<[u8; 3]>,
    },
    PaletteInventory {
        points: Vec<[u32; 2]>,
    },
    InspectRegion {
        x: u32,
        y: u32,
        w: u32,
        h: u32,
    },
    InspectPalette {
        x: u32,
        y: u32,
    },
    TiltSweep {
        out_dir: PathBuf,
        angles_deg: Vec<[f32; 2]>,
        #[serde(default)]
        region: Option<CaptureRegion>,
        #[serde(default)]
        max_edge: Option<u32>,
    },
    InspectView {
        path: Option<PathBuf>,
        region: Option<CaptureRegion>,
        sample: Option<[u32; 2]>,
        overlay: Option<f32>,
        grid: Option<u32>,
        #[serde(default)]
        view: vision::View,
        threshold: Option<f32>,
        max_edge: Option<u32>,
        out: Option<PathBuf>,
    },
    CompareSheet {
        paths: Vec<PathBuf>,
        out: PathBuf,
        max_edge: Option<u32>,
    },
    Capture {
        #[serde(default)]
        view: vision::View,
        threshold: Option<f32>,
        out: PathBuf,
        #[serde(default)]
        surface: CaptureSurface,
        #[serde(default)]
        region: Option<CaptureRegion>,
        #[serde(default)]
        max_edge: Option<u32>,
        /// Look at this frame of the film, counted from 1, and stay on the current one.
        #[serde(default)]
        frame: Option<u32>,
        /// Trace the drawings before and after the shown one over the picture.
        #[serde(default)]
        onion: bool,
        /// Look through the camera, as the film does.
        #[serde(default)]
        camera: bool,
    },
    BrushState {
        #[serde(default)]
        brush: Option<BrushKind>,
    },
    Render {
        out: String,
        #[serde(default)]
        mode: Option<String>,
        #[serde(default)]
        smooth_height: bool,
        #[serde(default)]
        normal_convention: Option<String>,
        #[serde(default)]
        bit_depth: Option<u32>,
    },
    AddInBetweens {
        #[serde(default)]
        from: Option<String>,
        #[serde(default)]
        to: Option<String>,
        count: u32,
        #[serde(default)]
        ease: crate::in_betweens::Ease,
        #[serde(default)]
        hold: Option<u32>,
        #[serde(default)]
        expected_revision: Option<u64>,
    },
    SetAutosave(recovery::Settings),
    AutosaveNow,
    ListRecovery {
        directory: Option<PathBuf>,
    },
    RunJob {
        directory: PathBuf,
        request: serde_json::Value,
    },
    SessionInfo,
    EstimateFilm {
        additional_drawings: u32,
    },
    PreflightFilm(safeguards::Preflight),
    StreamFilm(streaming::Options),
    /// Writes the film as a GIF, an MP4 or numbered images.
    RenderFilm {
        #[serde(default)]
        transparent: bool,
        #[serde(default)]
        light_keys: Vec<crate::film_export::LightKey>,
        out: std::path::PathBuf,
        #[serde(default)]
        repeat: Option<u32>,
        #[serde(default)]
        max_edge: Option<u32>,
    },
    TextureSet {
        out_dir: String,
        profile: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        alpha: bool,
        #[serde(default)]
        smooth_height: bool,
    },
    SetLighting {
        /// `null` returns to the flat view without studio lighting.
        lighting: Option<LightingConfig>,
    },
    SetCanvasSize {
        width: u32,
        height: u32,
    },
}

impl ServeRequest {
    /// The plate operation this is, with the revision it expects. Gives back any other request.
    pub(crate) fn into_plate_request(self) -> Result<(PlateRequest, Option<u64>), Self> {
        Ok(match self {
            Self::Plates => (PlateRequest::List, None),
            Self::AddPlate {
                name,
                above,
                expected_revision,
            } => (PlateRequest::Add { name, above }, expected_revision),
            Self::SelectPlate {
                plate,
                expected_revision,
            } => (PlateRequest::Select { plate }, expected_revision),
            Self::ChangePlate {
                plate,
                name,
                visible,
                offset,
                distance,
                above,
                expected_revision,
            } => {
                let change = PlateChange {
                    name,
                    visible,
                    offset,
                    distance,
                    above,
                };
                (PlateRequest::Change { plate, change }, expected_revision)
            }
            Self::DeletePlate {
                plate,
                expected_revision,
            } => (PlateRequest::Delete { plate }, expected_revision),
            Self::RestorePlate { expected_revision } => (PlateRequest::Restore, expected_revision),
            Self::AddDrawing {
                plate,
                copy_of,
                position,
                hold,
                expected_revision,
            } => (
                PlateRequest::AddDrawing {
                    plate,
                    copy_of,
                    position,
                    hold,
                },
                expected_revision,
            ),
            Self::ChangeDrawing {
                drawing,
                hold,
                offset,
                position,
                expected_revision,
            } => {
                let change = DrawingChange {
                    hold,
                    offset,
                    position,
                };
                (
                    PlateRequest::ChangeDrawing { drawing, change },
                    expected_revision,
                )
            }
            Self::DeleteDrawing {
                drawing,
                expected_revision,
            } => (PlateRequest::DeleteDrawing { drawing }, expected_revision),
            Self::SelectFrame {
                frame,
                plate,
                expected_revision,
            } => (
                PlateRequest::SelectFrame { frame, plate },
                expected_revision,
            ),
            Self::ChangeFilm {
                fps,
                expected_revision,
            } => (PlateRequest::SetSpeed { fps }, expected_revision),
            Self::SetCamera {
                keys,
                expected_revision,
            } => (PlateRequest::SetCamera { keys }, expected_revision),
            Self::AddInBetweens {
                from,
                to,
                count,
                ease,
                hold,
                expected_revision,
            } => {
                let request = crate::in_betweens::Request {
                    from,
                    to,
                    count,
                    ease,
                    hold,
                };
                (PlateRequest::AddInBetweens(request), expected_revision)
            }
            other => return Err(other),
        })
    }
}

fn default_radius() -> f32 {
    8.0
}

#[derive(Debug, Serialize)]
pub struct ServeResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

impl ServeResponse {
    fn ok(data: serde_json::Value) -> Self {
        Self {
            ok: true,
            error: None,
            details: None,
            data: Some(data),
        }
    }

    fn err(msg: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(msg.into()),
            details: None,
            data: None,
        }
    }
}

pub struct ServeSession {
    recovery: Option<recovery::Recovery>,
    job: Option<jobs::Job>,
    adapter: Option<String>,
    stroke_ids: Option<HashSet<String>>,
    book: Option<workspace::Book>,
    portrait: Option<portrait::Run>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    pub paint: PaintGpu,
    pub recording: Recording,
    base_dir: Option<PathBuf>,
    tile_state: bool,
    applied_len: usize,
    checkpoints: Vec<Checkpoint>,
    ink: Option<gpu::UnsettledInk>,
    revision: u64,
    batch_receipts: HashMap<String, BatchReceipt>,
    batch_undo: VecDeque<BatchUndo>,
    stroke_undo: VecDeque<StrokeUndo>,
    plates: Plates<plate_requests::Progress>,
}

fn pixel_offset<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<[i32; 2]>, D::Error> {
    use serde::de::Error;
    let Some(value) = Option::<serde_json::Value>::deserialize(input)? else {
        return Ok(None);
    };
    let pair = value
        .as_array()
        .filter(|a| a.len() == 2)
        .ok_or_else(|| D::Error::custom("offset must be [x, y] in whole pixels, e.g. [12, -3]"))?;
    let mut result = [0; 2];
    for (i, v) in pair.iter().enumerate() {
        result[i] = v
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .ok_or_else(|| {
                D::Error::custom(format!(
                    "offset[{i}] ({}) must be a whole pixel integer, got {v}. Example: [12, -3]",
                    ["x", "y"][i]
                ))
            })?;
    }
    Ok(Some(result))
}

impl ServeSession {
    pub fn new() -> Result<Self, String> {
        let inst = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12 | wgpu::Backends::VULKAN | wgpu::Backends::METAL,
            ..Default::default()
        });
        let (device, queue, adapter) =
            pollster::block_on(gpu::device_with_options(&inst, None, true))?;
        let paint = PaintGpu::new(&device);
        let mut session = Self::from_recording(device, queue, paint, Recording::default(), None)?;
        session.adapter = Some(adapter.get_info().name);
        Ok(session)
    }

    pub(crate) fn from_recording(
        device: wgpu::Device,
        queue: wgpu::Queue,
        paint: PaintGpu,
        recording: Recording,
        base_dir: Option<PathBuf>,
    ) -> Result<Self, String> {
        let mut session = Self::prepare_recording(device, queue, paint, recording, base_dir)?;
        session.advance_to_end()?;
        Ok(session)
    }

    fn prepare_recording(
        device: wgpu::Device,
        queue: wgpu::Queue,
        paint: PaintGpu,
        recording: Recording,
        base_dir: Option<PathBuf>,
    ) -> Result<Self, String> {
        let mut session = Self {
            recovery: None,
            job: None,
            adapter: None,
            stroke_ids: None,
            book: None,
            portrait: None,
            device,
            queue,
            paint,
            recording,
            base_dir,
            tile_state: false,
            applied_len: 0,
            checkpoints: Vec::new(),
            ink: None,
            revision: 0,
            batch_receipts: HashMap::new(),
            batch_undo: VecDeque::new(),
            stroke_undo: VecDeque::new(),
            plates: Plates::default(),
        };
        session.reset_gpu_to_start()?;
        Ok(session)
    }

    fn reset_gpu_to_start(&mut self) -> Result<(), String> {
        self.ink = None;
        self.paint.resize_canvas(self.recording.dims());
        crate::recording::apply_recording_lighting(
            &mut self.paint,
            self.recording.lighting.as_ref(),
        );
        self.tile_state = self.recording.tile.unwrap_or(false);
        self.paint.tile = self.tile_state;

        let mut commands = vec![Command::Initialize];
        equip_cabinet(&mut commands);
        if let Some(ref raw) = self.recording.underlayer_path {
            let resolved = crate::recording::resolve_path(self.base_dir.as_deref(), raw);
            let words = gpu::load_png_as_substrate_sized(&resolved, self.paint.dims)?;
            commands.push(Command::ImportUnderlayer(words));
        }
        self.submit_commands(&commands);
        self.applied_len = 0;
        self.checkpoints.clear();
        self.save_checkpoint();
        Ok(())
    }

    fn submit_commands(&mut self, commands: &[Command]) {
        self.submit(commands);
        self.settle_ink();
    }

    fn submit(&mut self, commands: &[Command]) {
        self.paint.paint_all(&self.device, &self.queue, commands);
    }

    fn settle_ink(&mut self) {
        self.paint.settle_ink(&self.device, &self.queue);
    }

    fn replay_from(&mut self, dirty_from: usize) -> Result<(), String> {
        self.ink = None;
        if self.return_to_checkpoint(dirty_from)? {
            // Paints on from there.
        } else if let Some(rewind) = self.plates.rewind(self.paint.dims) {
            self.submit(&rewind);
            self.tile_state = self.recording.tile.unwrap_or(false);
            self.paint.tile = self.tile_state;
            self.applied_len = 0;
        } else {
            self.reset_gpu_to_start()?;
        }
        self.advance_to_end()
    }

    fn advance_to_end(&mut self) -> Result<(), String> {
        self.advance_and_report(usize::MAX, true).map(|_| ())
    }

    /// Paints pending events and reports on each stroke at or after `report_from`.
    fn advance_and_report(
        &mut self,
        report_from: usize,
        checkpoints: bool,
    ) -> Result<Vec<StrokeMark>, String> {
        let mut report = Vec::new();
        let total = self.recording.events.len();
        let begin = self.applied_len;
        let mut last_progress = std::time::Instant::now();
        while self.applied_len < total {
            if let Some(job) = &mut self.job {
                if let Err(err) = job.check(self.applied_len - begin, total - begin) {
                    self.recording.events.truncate(self.applied_len);
                    self.stroke_ids = None;
                    self.ink = self.paint.keep_ink(&self.queue);
                    self.settle_ink();
                    return Err(err);
                }
            }
            let end = (self.applied_len + STRIDE).min(total);
            let mut cmds = Vec::new();
            let mut marks = Vec::new();
            let mut log = None;
            let dims = self.paint.dims;
            let mut submit = |commands: &mut Vec<Command>, tile| {
                self.paint.tile = tile;
                self.paint.paint_all(&self.device, &self.queue, commands);
                commands.clear();
            };
            for index in self.applied_len..end {
                let event = &self.recording.events[index];
                // Log on either side of the event, even if the stroke itself spans steps.
                let mark = index
                    .checked_sub(report_from)
                    .and_then(|i| StrokeMark::new(i, event, 0..0, dims, self.tile_state));
                let loads = mark.as_ref().map(|_| {
                    log.get_or_insert_with(|| {
                        std::sync::Arc::new(PaintGpu::brush_load_log(&self.device, STRIDE * 2))
                    })
                    .clone()
                });
                if let Some(log) = &loads {
                    cmds.push(Command::LogBrushLoads(log.clone(), marks.len() * 2));
                }
                compile_into(
                    std::slice::from_ref(event),
                    &mut self.tile_state,
                    self.base_dir.as_deref(),
                    dims,
                    &mut cmds,
                    &mut submit,
                )?;
                if let Some(log) = loads {
                    cmds.push(Command::LogBrushLoads(log, marks.len() * 2 + 1));
                }
                marks.extend(mark);
            }
            submit(&mut cmds, self.tile_state);
            if let Some(log) = log {
                StrokeMark::read_loads(&self.device, &log, &mut marks);
            }
            report.append(&mut marks);
            self.applied_len = end;
            if last_progress.elapsed().as_secs() >= 2 {
                let _ = writeln!(
                    std::io::stderr(),
                    "Studio processed {} of {} pending events",
                    end - begin,
                    total - begin
                );
                last_progress = std::time::Instant::now();
            }
            if checkpoints {
                self.pass_checkpoint();
            }
        }
        // Match --render. Events and checkpoints describe the wet ink. Only
        // the final picture includes the hundred steps of runoff.
        self.ink = self.paint.keep_ink(&self.queue);
        self.settle_ink();
        Ok(report)
    }

    /// Appends events only after every one of them compiles, so a rejected request
    /// leaves the recording, paint and revision unchanged.
    fn apply_events(&mut self, events: Vec<RecordedEvent>) -> Result<serde_json::Value, String> {
        self.append_pass(events, bulk::Diagnostics::Full, false, true)
    }

    fn append_pass(
        &mut self,
        events: Vec<RecordedEvent>,
        diagnostics: bulk::Diagnostics,
        profile: bool,
        checkpoints: bool,
    ) -> Result<serde_json::Value, String> {
        let begin = std::time::Instant::now();
        let mut tile = self.tile_state;
        let base_dir = self.base_dir.as_deref();
        let mut scratch = Vec::new();
        let mut check = |events: &[RecordedEvent]| {
            scratch.clear();
            compile_into(
                events,
                &mut tile,
                base_dir,
                self.paint.dims,
                &mut scratch,
                &mut |cmds, _| cmds.clear(),
            )
        };
        check(&self.recording.events[self.applied_len..])?;
        for (index, event) in events.iter().enumerate() {
            check(std::slice::from_ref(event))
                .map_err(|err| format!("events[{index}]: {err} Nothing was applied."))?;
        }
        drop(scratch);

        let validated = begin.elapsed();
        self.start_undo_boundary();
        let start = self.recording.events.len();
        let mut ids = self.stroke_ids.take();
        let prior = if ids.is_some() { start } else { 0 };
        self.recording.events.extend(events);
        let used = ids.get_or_insert_with(HashSet::new);
        used.extend(
            self.recording.events[prior..]
                .iter()
                .filter_map(|e| match e {
                    RecordedEvent::Stroke { id, .. } => id.clone(),
                    _ => None,
                }),
        );
        let assigned = self.recording.assign_new_ids(prior, used);
        self.stroke_ids = ids;
        let indexed = begin.elapsed();
        let timer = profile
            .then(|| bulk::Timer::start(&self.device, &self.queue))
            .flatten();
        if let Some(ink) = self.ink.take() {
            self.paint.resume_ink(&self.queue, ink);
        }
        let full = matches!(diagnostics, bulk::Diagnostics::Full);
        let (marks, compile_ms) = if full {
            (self.advance_and_report(start, checkpoints)?, None)
        } else {
            let time = if self.job.is_some() {
                self.advance_and_report(usize::MAX, checkpoints)?;
                0.0
            } else {
                self.prepare_pass(checkpoints)?
            };
            (
                Vec::new(),
                (!checkpoints && self.job.is_none()).then_some(time),
            )
        };
        let mut response = serde_json::json!({
            "applied_from": start,
            "events": self.recording.events.len(),
            "assigned_ids": assigned,
            "revision": self.revision,
        });
        if full {
            self.add_stroke_report(&mut response, start, &marks);
        } else {
            response.as_object_mut().unwrap().remove("assigned_ids");
            if matches!(diagnostics, bulk::Diagnostics::Summary) {
                response["summary"] = bulk::summary(&self.recording.events[start..]);
            }
        }
        if profile {
            let gpu = timer.and_then(|t| t.finish(&self.device, &self.queue));
            if gpu.is_none() {
                let _ = self.device.poll(wgpu::Maintain::Wait);
            }
            response["profile"] = serde_json::json!({
                "validation_ms":bulk::ms(validated),"index_ms":bulk::ms(indexed-validated),
                "preparation_ms":compile_ms,"gpu_span_ms":gpu,"elapsed_ms":bulk::ms(begin.elapsed()),
                "events":self.recording.events.len()-start,"checkpoints":checkpoints
            });
        }
        Ok(response)
    }

    fn start_undo_boundary(&mut self) {
        self.stroke_undo.clear();
        self.start_batch_undo_boundary();
    }

    /// Batches from before this can't be undone, but stroke changes still can.
    fn start_batch_undo_boundary(&mut self) {
        self.revision += 1;
        self.batch_undo.clear();
        self.paint.clear_undo_history();
    }

    pub fn handle_request(&mut self, req: ServeRequest) -> ServeResponse {
        let lighting = matches!(req, ServeRequest::SetLighting { .. });
        let before = self.revision;
        let result = self.handle_inner(req);
        if self.revision != before || (lighting && result.is_ok()) {
            self.mark_dirty();
        }
        match result {
            Ok(data) => ServeResponse::ok(data),
            Err(err) => ServeResponse::err(err),
        }
    }

    fn check_revision(&self, expected: u64) -> Result<(), String> {
        if expected != self.revision {
            return Err(format!(
                "Revision mismatch: expected {expected}, current revision {}.",
                self.revision
            ));
        }
        Ok(())
    }

    fn apply_batch(
        &mut self,
        id: String,
        name: String,
        expected_revision: u64,
        mut events: Vec<RecordedEvent>,
    ) -> Result<serde_json::Value, String> {
        let fingerprint = batch_fingerprint(&id, &name, expected_revision, &events)?;
        if let Some(receipt) = self.batch_receipts.get(&id) {
            if receipt.fingerprint != fingerprint {
                return Err(format!(
                    "Batch ID '{id}' was already used for a different request."
                ));
            }
            return Ok(self.batch_response(&id, true));
        }
        self.check_revision(expected_revision)?;
        if self.applied_len != self.recording.events.len() {
            return Err("Session recording is pending or incomplete. Reload a valid recording before applying a batch.".into());
        }
        if self.batch_receipts.len() >= MAX_BATCH_RECEIPTS {
            return Err(
                "Batch receipt limit reached. Save the recording and start a new serve process."
                    .into(),
            );
        }

        let known_ids: HashSet<_> = self
            .recording
            .events
            .iter()
            .filter_map(|event| match event {
                RecordedEvent::Stroke { id, .. } => id.as_deref(),
                _ => None,
            })
            .collect();
        let (batch_commands, mut marks) =
            prepare_batch(&mut events, &name, self.paint.dims, self.tile_state, |id| {
                known_ids.contains(id)
            })?;

        let event_index = self.recording.events.len();
        self.submit(&[Command::Snapshot]);
        self.submit_reported(&batch_commands, &mut marks);
        let _ = self.device.poll(wgpu::Maintain::Wait);
        self.recording.events.extend(events);
        self.recording.ensure_stroke_ids();
        self.applied_len = self.recording.events.len();
        if self.batch_undo.len() == self.paint.dims.max_history() {
            self.batch_undo.pop_front();
        }
        self.batch_undo.push_back(BatchUndo {
            ink: self.ink.clone(),
            id: id.clone(),
            event_index,
        });
        // Oil batches can only change ink by clearing the canvas.
        if batch_commands
            .iter()
            .any(|c| matches!(c, Command::Clear(gpu::Surface::Canvas)))
        {
            self.ink = None;
        }
        self.revision += 1;
        self.batch_receipts.insert(
            id.clone(),
            BatchReceipt {
                fingerprint,
                name,
                committed_revision: self.revision,
                undone: false,
            },
        );
        let mut response = self.batch_response(&id, false);
        self.add_stroke_report(&mut response, event_index, &marks);
        Ok(response)
    }

    fn batch_response(&self, id: &str, duplicate: bool) -> serde_json::Value {
        let receipt = &self.batch_receipts[id];
        serde_json::json!({
            "id": id, "name": receipt.name, "duplicate": duplicate,
            "status": if receipt.undone { "undone" } else { "committed" },
            "committed_revision": receipt.committed_revision, "revision": self.revision,
            "events": self.recording.events.len(), "undo_depth": self.batch_undo.len()
        })
    }

    fn undo_batch(
        &mut self,
        id: &str,
        expected_revision: u64,
    ) -> Result<serde_json::Value, String> {
        if self
            .batch_receipts
            .get(id)
            .is_some_and(|receipt| receipt.undone)
        {
            return Ok(self.batch_response(id, true));
        }
        self.check_revision(expected_revision)?;
        let mark = self
            .batch_undo
            .back()
            .filter(|mark| mark.id == id)
            .ok_or("Only the latest retained batch can be undone.")?;
        let start = mark.event_index;
        self.ink = mark.ink.clone();
        self.submit_commands(&[Command::Undo]);
        let _ = self.device.poll(wgpu::Maintain::Wait);
        self.recording.events.truncate(start);
        self.applied_len = start;
        self.checkpoints
            .retain(|checkpoint| checkpoint.event_index <= start);
        self.batch_undo.pop_back();
        self.batch_receipts.get_mut(id).unwrap().undone = true;
        self.revision += 1;
        Ok(self.batch_response(id, false))
    }

    fn capture(
        &mut self,
        out: &Path,
        surface: CaptureSurface,
        region: Option<CaptureRegion>,
        max_edge: Option<u32>,
        onion: bool,
        view: vision::View,
        threshold: Option<f32>,
    ) -> Result<serde_json::Value, String> {
        let bounds = capture_bounds(self.paint.dims, out, surface, region, max_edge)?;
        let (device, queue) = (self.device.clone(), self.queue.clone());
        let [_, _, width, height] = bounds;
        let dims = CanvasDims { width, height };
        if matches!(view, vision::View::Wetness | vision::View::Thickness) {
            if onion || !matches!(surface, CaptureSurface::Canvas) {
                return Err("Use the active canvas for physical maps".into());
            }
            let pixels = if view == vision::View::Wetness {
                self.paint.wet_map(&device, &queue, bounds)?
            } else {
                let full = self
                    .paint
                    .readback_rgba_bytes(&device, &queue, ExportKind::Height)?;
                vision::crop(&full, self.paint.dims, bounds)
            };
            return write_capture(out, surface, bounds, self.paint.dims, max_edge, pixels);
        }
        let pixels = match surface {
            CaptureSurface::Canvas if onion => {
                let [_, _, width, height] = bounds;
                let buffer =
                    (self.plates).capture_onion(&device, &queue, &mut self.paint, bounds)?;
                PaintGpu::read_picture(&device, &buffer, CanvasDims { width, height })?
            }
            CaptureSurface::Canvas => {
                (self.shown()).readback_display_region(&device, &queue, bounds)?
            }
            CaptureSurface::Palette => {
                (self.paint).readback_display_region(&device, &queue, bounds)?
            }
        };
        write_capture(
            out,
            surface,
            bounds,
            self.paint.dims,
            max_edge,
            vision::filter(pixels, dims, view, threshold)?,
        )
    }

    fn tilt_sweep(
        &mut self,
        out_dir: &Path,
        angles: &[[f32; 2]],
        region: Option<CaptureRegion>,
        max_edge: Option<u32>,
    ) -> Result<serde_json::Value, String> {
        if !(1..=16).contains(&angles.len())
            || angles
                .iter()
                .flatten()
                .any(|angle| !(-45.0..=45.0).contains(angle))
        {
            return Err("Provide 1–16 [yaw, pitch] pairs in degrees, each within ±45.".into());
        }
        let canvas = self.paint.dims;
        let surface = CaptureSurface::Canvas;
        let bounds = capture_bounds(canvas, Path::new("view.png"), surface, region, max_edge)?;
        let mut views = Vec::with_capacity(angles.len());
        let (device, queue, revision) = (self.device.clone(), self.queue.clone(), self.revision);
        let shown = self.shown();
        for (index, &[yaw, pitch]) in angles.iter().enumerate() {
            let tilt = egui::vec2(yaw, pitch);
            let lit = shown.readback_tilt_view(&device, &queue, bounds, tilt, false)?;
            let reflection = shown.readback_tilt_view(&device, &queue, bounds, tilt, true)?;
            let (sum, peak) =
                reflection
                    .chunks_exact(4)
                    .fold((0.0_f64, 0.0_f64), |(sum, peak), px| {
                        let luma = 0.2126 * f64::from(px[0])
                            + 0.7152 * f64::from(px[1])
                            + 0.0722 * f64::from(px[2]);
                        (sum + luma, peak.max(luma))
                    });
            let lit_out = out_dir.join(format!("view-{index:02}-lit.png"));
            let reflection_out = out_dir.join(format!("view-{index:02}-reflection.png"));
            let lit = write_capture(&lit_out, surface, bounds, canvas, max_edge, lit)?;
            let reflection = write_capture(
                &reflection_out,
                surface,
                bounds,
                canvas,
                max_edge,
                reflection,
            )?;
            views.push(serde_json::json!({
                "tilt_deg": [yaw, pitch],
                "lit": lit,
                "reflection": reflection,
                "mean_reflection_srgb_luma": sum / f64::from(bounds[2] * bounds[3]),
                "peak_reflection_srgb_luma": peak,
            }));
        }
        Ok(serde_json::json!({ "revision": revision, "bounds": bounds, "views": views }))
    }

    fn handle_inner(&mut self, req: ServeRequest) -> Result<serde_json::Value, String> {
        // An edit, restore or switch to a different drawing may replace ids.
        if !matches!(
            req,
            ServeRequest::Apply { .. } | ServeRequest::BulkApply { .. }
        ) {
            self.stroke_ids = None;
        }
        let hits = match &req {
            ServeRequest::ApplyBatch { id, .. } if self.batch_receipts.contains_key(id) => {
                Vec::new()
            }
            ServeRequest::Apply { events }
            | ServeRequest::BulkApply { events, .. }
            | ServeRequest::ApplyBatch { events, .. }
            | ServeRequest::PlanMarks { events } => self.guard_regions(events)?,
            _ => Vec::new(),
        };
        let mut result = self.execute(req)?;
        if !hits.is_empty() {
            for hit in &hits {
                if hit["mode"] == "warn" {
                    if result.get("warnings").is_none() {
                        result["warnings"] = serde_json::json!([]);
                    }
                    if let Some(w) = result["warnings"].as_array_mut() {
                        w.push(serde_json::json!(format!(
                            "Touches region {}. {}",
                            hit["region"], hit["notes"]
                        )));
                    }
                }
            }
            result["region_contacts"] = serde_json::Value::Array(hits);
        }
        Ok(result)
    }

    fn check_label(&self, index: usize) -> Result<(), String> {
        let Some(old @ RecordedEvent::Lettering { .. }) = self.recording.events.get(index) else {
            return Err("index must identify a lettering event from list_text".into());
        };
        self.guard_regions(std::slice::from_ref(old))?;
        Ok(())
    }

    fn put_label(
        &mut self,
        style: crate::lettering::Style,
        edit: Option<usize>,
        expected: Option<u64>,
    ) -> Result<serde_json::Value, String> {
        if let Some(rev) = expected {
            self.check_revision(rev)?;
        }
        if let Some(index) = edit {
            self.check_label(index)?;
        }
        let (layer, mut result) = style.layout(self.paint.dims)?;
        if result["spans"] == 0 {
            return Err("Text falls entirely outside the canvas. Check measure_text.".into());
        }
        let event = RecordedEvent::Lettering {
            layer: Box::new(layer),
        };
        self.plates.check_event(&event)?;
        result["region_contacts"] =
            serde_json::json!(self.guard_regions(std::slice::from_ref(&event))?);
        let index = edit.unwrap_or(self.recording.events.len());
        self.change_recording(|r| {
            if edit.is_some() {
                r.events[index] = event;
            } else {
                r.events.push(event);
            }
            Ok(index)
        })?;
        result["index"] = serde_json::json!(index);
        result["revision"] = serde_json::json!(self.revision);
        Ok(result)
    }

    fn execute(&mut self, req: ServeRequest) -> Result<serde_json::Value, String> {
        if self.portrait.is_some() {
            self.guard_portrait(&req)?;
        }
        // Reject semantic material errors before legacy operations advance the revision.
        match &req {
            ServeRequest::LoadRecording {
                recording: Some(recording),
                ..
            } => {
                for event in &recording.events {
                    event.validate_material()?;
                }
            }
            _ => {}
        }
        let events = match &req {
            ServeRequest::Apply { events }
            | ServeRequest::BulkApply { events, .. }
            | ServeRequest::ApplyBatch { events, .. } => &events[..],
            _ => &[],
        };
        for event in events {
            self.plates.check_event(event)?;
        }
        let req = match req.into_plate_request() {
            Ok((request, expected_revision)) => return self.run_plates(request, expected_revision),
            Err(req) => req,
        };

        if matches!(
            req,
            ServeRequest::LoadRecording { .. } | ServeRequest::SetCanvasSize { .. }
        ) {
            self.start_undo_boundary();
        }
        match req {
            ServeRequest::ListFonts => Ok(serde_json::json!({"fonts":crate::lettering::fonts()})),
            ServeRequest::ListText => {
                let labels: Vec<_> = self
                    .recording
                    .events
                    .iter()
                    .enumerate()
                    .filter_map(|(index, e)| {
                        if let RecordedEvent::Lettering { layer } = e {
                            Some(serde_json::json!({"index":index,"style":layer.style}))
                        } else {
                            None
                        }
                    })
                    .collect();
                Ok(serde_json::json!({"labels":labels,"revision":self.revision}))
            }
            ServeRequest::MeasureText { style } => Ok(style.layout(self.paint.dims)?.1),
            ServeRequest::TextToMask { style, out } => {
                let (layer, info) = style.layout(self.paint.dims)?;
                if out
                    .extension()
                    .is_none_or(|ext| !ext.eq_ignore_ascii_case("png"))
                {
                    return Err("Mask output must end in .png".into());
                }
                layer.save_mask(self.paint.dims, &out)?;
                Ok(info)
            }
            ServeRequest::AddText {
                mut style,
                expected_revision,
            } => {
                style.relief = 0.;
                self.put_label(*style, None, expected_revision)
            }
            ServeRequest::PaintText {
                mut style,
                expected_revision,
            } => {
                if style.relief == 0. {
                    style.relief = 3.;
                }
                self.put_label(*style, None, expected_revision)
            }
            ServeRequest::EditText {
                index,
                style,
                expected_revision,
            } => self.put_label(*style, Some(index), expected_revision),
            ServeRequest::DeleteText {
                index,
                expected_revision,
            } => {
                if let Some(rev) = expected_revision {
                    self.check_revision(rev)?;
                }
                self.check_label(index)?;
                self.change_recording(|r| {
                    r.events.remove(index);
                    Ok(index)
                })?;
                Ok(serde_json::json!({"deleted":index,"revision":self.revision}))
            }
            ServeRequest::Workspace { request } => self.workspace(*request),
            ServeRequest::WorkflowStart { workflow, out } => {
                self.start_portrait(&workflow, out, false)
            }
            ServeRequest::WorkflowResume { out } => {
                self.start_portrait(crate::workflows::LAYERED.id, out, true)
            }
            ServeRequest::WorkflowStatus => self.portrait_status(),
            ServeRequest::WorkflowFrame => self.portrait_frame(),
            ServeRequest::WorkflowCheckpoint { stage, notes } => {
                self.portrait_checkpoint(stage, notes)
            }
            ServeRequest::WorkflowFinish { mp4 } => self.finish_portrait(mp4),
            req @ (ServeRequest::PlanScene { .. }
            | ServeRequest::InspectFlicker { .. }
            | ServeRequest::PlanTarget(_)
            | ServeRequest::PlanClip { .. }
            | ServeRequest::MaterialPresets
            | ServeRequest::InspectDifference { .. }
            | ServeRequest::InspectCoverage { .. }
            | ServeRequest::InspectTile { .. }
            | ServeRequest::InspectScale { .. }
            | ServeRequest::InspectComposite { .. }
            | ServeRequest::PlanCorrections { .. }) => self.production(req),
            ServeRequest::Ping => Ok(serde_json::json!({
            "gpu_memory":self.device.generate_allocator_report().map(|r|serde_json::json!({"allocated_bytes":r.total_allocated_bytes,"reserved_bytes":r.total_reserved_bytes})),
                "version": env!("CARGO_PKG_VERSION"),
                "events": self.recording.events.len(),
                "checkpoints": self.checkpoints.len(),
                "checkpoint_bytes": self.checkpoint_bytes(),
                "revision": self.revision,
                "undo_depth": self.batch_undo.len(),
                "stroke_undo_depth": self.stroke_undo.len(),
            })),
            ServeRequest::ApplyBatch {
                id,
                name,
                expected_revision,
                events,
            } => self.apply_batch(id, name, expected_revision, events),
            ServeRequest::UndoBatch {
                id,
                expected_revision,
            } => self.undo_batch(&id, expected_revision),
            ServeRequest::OpenProject { path } => self.open_project(&path),
            ServeRequest::LoadRecording { path, recording } => {
                let (mut recording, base_dir) = if let Some(path) = path {
                    let path = PathBuf::from(path);
                    let text = crate::recording::read_text(&path).map_err(|e| e.to_string())?;
                    let base = path.parent().filter(|d| !d.as_os_str().is_empty());
                    (Recording::parse(&text)?, base.map(Path::to_path_buf))
                } else if let Some(mut rec) = recording {
                    rec.upgrade_legacy_reservoirs();
                    (rec, None)
                } else {
                    return Err("load_recording requires 'path' or 'recording'.".into());
                };
                let assigned = recording.ensure_stroke_ids();
                // Even a late event can fail (for example, a missing underlayer).
                // Keep the old easel and every parked drawing until replay succeeds.
                let mut paint = self.paint.sibling_at(recording.dims());
                paint.drop_coats();
                let mut next = Self::prepare_recording(
                    self.device.clone(),
                    self.queue.clone(),
                    paint,
                    recording,
                    base_dir,
                )?;
                // A cancelled replay discards the temporary canvas, retaining the old film.
                next.job = self.job.take();
                let replay = next.advance_to_end();
                if let Err(error) = replay {
                    self.job = next.job.take();
                    return Err(error);
                }
                next.recovery = self.recovery.take();
                next.adapter = self.adapter.take();
                next.revision = self.revision;
                next.batch_receipts = std::mem::take(&mut self.batch_receipts);
                *self = next;
                Ok(serde_json::json!({
                    "events": self.recording.events.len(),
                    "assigned_ids": assigned,
                }))
            }
            ServeRequest::SaveRecording { path } => {
                crate::recording::save(Path::new(&path), &self.recording)?;
                Ok(serde_json::json!({ "saved": path, "events": self.recording.events.len() }))
            }
            ServeRequest::BulkApply {
                events,
                diagnostics,
                profile,
                checkpoints,
            } => {
                if events.iter().any(|e| {
                    matches!(
                        e,
                        RecordedEvent::ImportReference { .. }
                            | RecordedEvent::ImportUnderlayer { .. }
                    )
                }) {
                    return Err("Send image imports separately through apply.".into());
                }
                self.append_pass(events, diagnostics, profile, checkpoints)
            }
            ServeRequest::Apply { events } => self.apply_events(events),
            ServeRequest::ChangeMix {
                index,
                recipe,
                expected_revision,
            } => {
                if let Some(rev) = expected_revision {
                    self.check_revision(rev)?;
                }
                let normalized = gestures::ratio(recipe)?;
                self.change_recording(|r| {
                    let Some(RecordedEvent::SetMix { recipe, .. }) = r.events.get_mut(index) else {
                        return Err("index must identify a set_mix event in this drawing".into());
                    };
                    *recipe = normalized;
                    Ok(index)
                })?;
                Ok(serde_json::json!({"index":index,"recipe":normalized,"revision":self.revision}))
            }
            ServeRequest::MoveStroke { id, dx, dy } => {
                let idx = self.change_recording(|recording| recording.move_stroke(&id, dx, dy))?;
                Ok(serde_json::json!({ "id": id, "replayed_from": idx }))
            }
            ServeRequest::EditStroke {
                id,
                diameter,
                angle_deg,
                pressure_scale,
                brush,
                group,
            } => {
                let edit = StrokeEdit {
                    diameter,
                    angle_deg,
                    pressure_scale,
                    brush,
                    group,
                };
                let idx = self.change_recording(|recording| recording.edit_stroke(&id, &edit))?;
                Ok(serde_json::json!({ "id": id, "replayed_from": idx }))
            }
            ServeRequest::DeleteStroke { id } => {
                let idx = self.change_recording(|recording| recording.delete_stroke(&id))?;
                Ok(
                    serde_json::json!({ "id": id, "replayed_from": idx, "events": self.recording.events.len() }),
                )
            }
            ServeRequest::ReorderStroke { id, before_id } => {
                let idx = self.change_recording(|recording| {
                    recording.reorder_stroke(&id, before_id.as_deref())
                })?;
                Ok(serde_json::json!({ "id": id, "replayed_from": idx }))
            }
            ServeRequest::ChangeStrokes {
                changes,
                expected_revision,
            } => self.change_strokes(&changes, expected_revision),
            ServeRequest::UndoStrokes { expected_revision } => self.undo_strokes(expected_revision),
            ServeRequest::ReadStrokes {
                id,
                ids,
                group,
                indexes,
                inside,
                selected,
                samples,
            } => {
                let target = Target {
                    id,
                    ids,
                    group,
                    indexes,
                    inside,
                    selected,
                };
                let mut reply =
                    stroke_changes::read(&self.recording.events, &target, &[], samples)?;
                reply["revision"] = self.revision.into();
                Ok(reply)
            }
            ServeRequest::StrokesAt { x, y, radius } => {
                let hits = self.recording.strokes_at(x, y, radius);
                Ok(serde_json::json!({ "hits": hits }))
            }
            ServeRequest::InspectCustomJars => {
                let jars: Vec<_> = self
                    .paint
                    .inspect_custom_jars(&self.device, &self.queue)?
                    .into_iter()
                    .enumerate()
                    .map(|(slot, (mass, material))| {
                        serde_json::json!({
                            "slot": slot, "mass": mass, "material": material_values(material),
                        })
                    })
                    .collect();
                Ok(serde_json::json!({ "jars": jars }))
            }
            ServeRequest::InspectPixel { x, y } => {
                let d = self
                    .paint
                    .sample_diagnostics(&self.device, &self.queue, x, y);
                Ok(pixel_inspection(
                    x.min(self.paint.dims.width - 1),
                    y.min(self.paint.dims.height - 1),
                    &d,
                ))
            }
            ServeRequest::InspectRegion { x, y, w, h } => {
                let x0 = x.min(self.paint.dims.width - 1);
                let y0 = y.min(self.paint.dims.height - 1);
                let x1 = (x0 + w.max(1)).min(self.paint.dims.width);
                let y1 = (y0 + h.max(1)).min(self.paint.dims.height);
                let (device, queue) = (self.device.clone(), self.queue.clone());
                let shown = self.shown();
                let color_bytes = shown.readback_rgba_bytes(&device, &queue, ExportKind::Color)?;
                let transp_bytes =
                    shown.readback_rgba_bytes(&device, &queue, ExportKind::Transparent)?;
                let height_bytes =
                    shown.readback_rgba_bytes(&device, &queue, ExportKind::Height)?;
                let mut count = 0u64;
                let mut sum_rgb = [0u64; 3];
                let mut covered = 0u64;
                let mut sum_h = 0u64;
                let mut max_h = 0u8;
                for py in y0..y1 {
                    for px in x0..x1 {
                        let i = ((py * self.paint.dims.width + px) * 4) as usize;
                        sum_rgb[0] += u64::from(color_bytes[i]);
                        sum_rgb[1] += u64::from(color_bytes[i + 1]);
                        sum_rgb[2] += u64::from(color_bytes[i + 2]);
                        if transp_bytes[i + 3] > 0 {
                            covered += 1;
                        }
                        let hv = height_bytes[i];
                        sum_h += u64::from(hv);
                        max_h = max_h.max(hv);
                        count += 1;
                    }
                }
                let n = count.max(1) as f64;
                Ok(serde_json::json!({
                    "bounds": [x0, y0, x1 - x0, y1 - y0],
                    "mean_srgb": [sum_rgb[0] as f64 / n, sum_rgb[1] as f64 / n, sum_rgb[2] as f64 / n],
                    "coverage_pct": (covered as f64 / n) * 100.0,
                    "mean_height": sum_h as f64 / n,
                    "max_height": max_h,
                }))
            }
            ServeRequest::SaveRecipe { path, recipe } => procedural::file(&path, Some(recipe)),
            ServeRequest::ListRecipes => procedural::list(),
            ServeRequest::GetRecipe { id } => procedural::get(&id),
            ServeRequest::LoadRecipe { path } => procedural::file(&path, None),
            ServeRequest::PlanMarks { events } => {
                let mut tile = self.tile_state;
                let mut scratch = Vec::new();
                let mut count = 0;
                let mut samples = 0;
                for event in &events {
                    samples += validate_batch_event(event, self.paint.dims)?;
                }
                compile_into(
                    &events,
                    &mut tile,
                    self.base_dir.as_deref(),
                    self.paint.dims,
                    &mut scratch,
                    &mut |cmds, _| {
                        count += cmds.len();
                        cmds.clear();
                    },
                )?;
                count += scratch.len();
                Ok(
                    serde_json::json!({"events":events,"commands":count,"samples":samples,"revision":self.revision,
                    "fits_batch":!events.is_empty()&&events.len()<=MAX_BATCH_EVENTS && samples<=MAX_BATCH_SAMPLES && count<MAX_COMMANDS}),
                )
            }
            ServeRequest::MixPredict {
                recipe,
                mass,
                target,
            } => {
                let recipe = gestures::ratio(recipe)?;
                let mass = mass.unwrap_or(0.9);
                if !(0.0..=100.).contains(&mass) {
                    return Err("Mass must be 0–100".into());
                }
                let srgb = crate::pigment::rgb(recipe.map(|v| v * mass));
                let delta = target
                    .map(|t| std::array::from_fn::<_, 3, _>(|i| srgb[i] as i16 - t[i] as i16));
                Ok(serde_json::json!({"recipe":recipe,"mass":mass,"srgb":srgb,"delta_rgb":delta}))
            }
            ServeRequest::PaletteInventory { points } => {
                if points.is_empty() || points.len() > 64 {
                    return Err("Supply 1–64 palette points".into());
                }
                let samples = points
                    .into_iter()
                    .map(|[x, y]| self.handle_inner(ServeRequest::InspectPalette { x, y }))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(serde_json::json!({"samples":samples}))
            }
            ServeRequest::InspectPalette { x, y } => {
                let [_, _, width, height] = self.paint.dims.palette_bounds();
                if x >= width || y >= height {
                    return Err(format!("Palette point must be inside {width} x {height}."));
                }
                let (wet_channels, srgb) =
                    self.paint
                        .readback_palette_pixel(&self.device, &self.queue, x, y)?;
                Ok(serde_json::json!({
                    "x": x, "y": y, "srgb": srgb, "wet_channels": wet_channels,
                    "wet_total": wet_channels.iter().sum::<f32>()
                }))
            }
            ServeRequest::TiltSweep {
                out_dir,
                angles_deg,
                region,
                max_edge,
            } => self.tilt_sweep(&out_dir, &angles_deg, region, max_edge),
            ServeRequest::InspectView {
                path,
                region,
                sample,
                overlay,
                grid,
                view,
                threshold,
                max_edge,
                out,
            } => self.inspect_view(
                path, region, sample, overlay, grid, view, threshold, max_edge, out,
            ),
            ServeRequest::CompareSheet {
                paths,
                out,
                max_edge,
            } => vision::sheet(&paths, &out, max_edge.unwrap_or(600)),
            ServeRequest::Capture {
                view,
                threshold,
                out,
                surface,
                region,
                max_edge,
                frame,
                onion,
                camera,
            } => {
                if (camera || frame.is_some())
                    && matches!(view, vision::View::Wetness | vision::View::Thickness)
                {
                    return Err("Physical maps show the active drawing only".into());
                }
                self.plates.check_look(onion, camera)?;
                let frame = frame.map(|frame| self.plates.check_frame(frame));
                self.plates.peek(frame.transpose()?);
                self.plates.look_through(camera);
                let result = self.capture(&out, surface, region, max_edge, onion, view, threshold);
                self.plates.peek(None);
                self.plates.look_through(false);
                result
            }
            ServeRequest::BrushState { brush } => {
                let d = self
                    .paint
                    .sample_diagnostics(&self.device, &self.queue, 0, 0);
                let target_idx = brush.map(|b| match b {
                    BrushKind::Round => 0,
                    BrushKind::Flat => 1,
                    BrushKind::Filbert => 2,
                    BrushKind::Fan => 3,
                    BrushKind::PaletteKnife => 4,
                    BrushKind::SoftMop => 5,
                });
                const NAMES: [&str; 6] = [
                    "Round",
                    "Flat",
                    "Filbert",
                    "Fan",
                    "Palette knife",
                    "Soft mop",
                ];
                let brushes: Vec<serde_json::Value> = crate::gpu::Brush::ALL
                    .into_iter()
                    .enumerate()
                    .filter(|&(idx, _)| target_idx.is_none_or(|t| idx == t))
                    .map(|(idx, brush)| {
                        let mut channels = [0.0; 8];
                        for lane in brush.load_lanes() {
                            for (total, value) in
                                channels.iter_mut().zip(d.brush_loads[lane as usize])
                            {
                                *total += value;
                            }
                        }
                        let lanes: Vec<_> = brush
                            .load_lanes()
                            .enumerate()
                            .map(|(index, lane)| {
                                let lane = lane as usize;
                                let name = if brush.load_lanes().len() == 3 {
                                    ["left", "middle", "right"][index]
                                } else {
                                    "single"
                                };
                                serde_json::json!({
                                    "lane": name,
                                    "load": d.brush_loads[lane].iter().sum::<f32>(),
                                    "material": material_values(d.brush_sheen[lane]),
                                })
                            })
                            .collect();
                        let load: f32 = channels.iter().sum();
                        serde_json::json!({
                            "brush": NAMES[idx],
                            "load": load,
                            "load_pct": stroke_report::percent(load),
                            "channels": channels,
                            "srgb": crate::pigment::rgb(channels),
                            "auto_flow": d.auto_flow[idx],
                            "feed_recipe": d.feed_recipes[idx],
                            "feed_material": material_values(d.feed_sheen[idx]),
                            "lanes": lanes,
                        })
                    })
                    .collect();
                Ok(serde_json::json!({ "brushes": brushes }))
            }
            ServeRequest::Render {
                out,
                mode,
                smooth_height,
                normal_convention,
                bit_depth,
            } => {
                let mode_str = mode.as_deref().unwrap_or("color");
                let export_bits = crate::recording::parse_bit_depth(bit_depth)?;
                let modes = parse_export_modes(mode_str)?;
                let gl_normals = match normal_convention.as_deref().unwrap_or("dx") {
                    "dx" => false,
                    "gl" => true,
                    other => return Err(format!("Unknown normal_convention '{other}'.")),
                };
                self.paint.smooth_height = smooth_height;
                self.paint.gl_normals = gl_normals;
                self.paint.export_bits = export_bits;
                let out_path = PathBuf::from(&out);
                let multi = modes.len() > 1;
                let mut files = Vec::with_capacity(modes.len());
                if out_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("pigment"))
                {
                    if self.applied_len != self.recording.events.len() {
                        // Legacy resize can leave the recording pending. Preserve
                        // its existing replay-on-export behavior at that boundary.
                        render_modes_on_gpu(
                            &self.device,
                            &self.queue,
                            &mut self.paint,
                            &self.recording,
                            self.base_dir.as_deref(),
                            None,
                            &out_path,
                            &modes,
                        )?;
                    } else {
                        save_with_plates(
                            &self.device,
                            &self.queue,
                            &self.paint,
                            &self.recording,
                            &self.plates,
                            &out_path,
                        )?;
                    }
                    files.push(serde_json::json!({ "mode": "project", "out": out }));
                } else {
                    let (device, queue) = (self.device.clone(), self.queue.clone());
                    let shown = self.shown();
                    for (mode_name, kind) in modes {
                        let target = format_mode_out_path(&out_path, &mode_name, multi);
                        if let Some(parent) = target.parent().filter(|p| !p.as_os_str().is_empty())
                        {
                            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                        }
                        shown.export_png(&device, &queue, kind, &target)?;
                        files.push(serde_json::json!({ "mode": mode_name, "out": target.display().to_string() }));
                    }
                }
                Ok(serde_json::json!({ "files": files }))
            }
            ServeRequest::SetAutosave(settings) => self.configure_recovery(settings),
            ServeRequest::AutosaveNow => self.snapshot(),
            ServeRequest::ListRecovery { directory } => self.list_recovery(directory),
            ServeRequest::RunJob { directory, request } => self.run_job(directory, request),
            ServeRequest::SessionInfo => self.session_info(),
            ServeRequest::EstimateFilm {
                additional_drawings,
            } => Ok(self.plates.estimate(self.paint.dims, additional_drawings)),
            ServeRequest::PreflightFilm(options) => self.preflight(options),
            ServeRequest::StreamFilm(options) => self.stream_film(options),
            ServeRequest::RenderFilm {
                transparent,
                light_keys,
                out,
                repeat,
                max_edge,
            } => {
                let request = crate::film_export::Request {
                    effects: crate::film_export::Effects {
                        transparent,
                        light_keys,
                    },
                    out,
                    repeat,
                    max_edge,
                };
                self.render_film(request)
            }
            ServeRequest::TextureSet {
                out_dir,
                profile,
                name,
                alpha,
                smooth_height,
            } => {
                let options = crate::texture_set::TextureSetOptions {
                    profile: crate::texture_set::Profile::parse(&profile)?,
                    name,
                    alpha,
                    smooth_height,
                };
                let (device, queue) = (self.device.clone(), self.queue.clone());
                crate::texture_set::export_texture_set(
                    &device,
                    &queue,
                    self.shown(),
                    std::path::Path::new(&out_dir),
                    &options,
                )
            }
            ServeRequest::SetLighting { lighting } => {
                self.recording.lighting = lighting;
                crate::recording::apply_recording_lighting(
                    &mut self.paint,
                    self.recording.lighting.as_ref(),
                );
                let redraw = gpu::Dab::operation(self.paint.dims.canvas_bounds(), 1);
                self.submit(&[Command::Dab(redraw)]);
                Ok(serde_json::json!({
                    "lighting": self.recording.lighting,
                    "revision": self.revision,
                }))
            }
            ServeRequest::SetCanvasSize { width, height } => {
                self.drop_plates();
                let dims = gpu::CanvasDims::new(width, height);
                self.recording.canvas_width = Some(dims.width);
                self.recording.canvas_height = Some(dims.height);
                self.paint.resize_canvas(dims);
                self.checkpoints.clear();
                self.applied_len = 0;
                self.reset_gpu_to_start()?;
                Ok(serde_json::json!({ "width": dims.width, "height": dims.height }))
            }
            ServeRequest::Plates
            | ServeRequest::AddPlate { .. }
            | ServeRequest::SelectPlate { .. }
            | ServeRequest::ChangePlate { .. }
            | ServeRequest::DeletePlate { .. }
            | ServeRequest::RestorePlate { .. }
            | ServeRequest::AddDrawing { .. }
            | ServeRequest::ChangeDrawing { .. }
            | ServeRequest::DeleteDrawing { .. }
            | ServeRequest::SelectFrame { .. }
            | ServeRequest::ChangeFilm { .. }
            | ServeRequest::SetCamera { .. }
            | ServeRequest::AddInBetweens { .. } => unreachable!("handled above"),
        }
    }
}

pub(crate) fn batch_fingerprint(
    id: &str,
    name: &str,
    expected_revision: u64,
    events: &[RecordedEvent],
) -> Result<u64, String> {
    if id.is_empty() || id.len() > 96 || name.trim().is_empty() || name.len() > 128 {
        return Err(
            "Batch requires an ID of 1 to 96 bytes and a nonblank name of up to 128 bytes.".into(),
        );
    }
    if events.is_empty() || events.len() > MAX_BATCH_EVENTS {
        return Err(format!("Batch requires 1 to {MAX_BATCH_EVENTS} events."));
    }
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    expected_revision.hash(&mut hasher);
    serde_json::to_vec(&events)
        .map_err(|err| err.to_string())?
        .hash(&mut hasher);
    Ok(hasher.finish())
}

pub(crate) fn prepare_batch(
    events: &mut [RecordedEvent],
    name: &str,
    dims: CanvasDims,
    mut tile: bool,
    contains_id: impl Fn(&str) -> bool,
) -> Result<(Vec<Command>, Vec<StrokeMark>), String> {
    let mut commands = Vec::new();
    let mut marks = Vec::new();
    let mut sample_count = 0;
    let mut stroke_ids = HashSet::new();
    for (index, event) in events.iter().enumerate() {
        sample_count += validate_batch_event(event, dims)?;
        if sample_count > MAX_BATCH_SAMPLES {
            return Err(format!("Batch exceeds {MAX_BATCH_SAMPLES} stroke samples."));
        }
        if let RecordedEvent::Stroke {
            id: Some(stroke_id),
            ..
        } = event
        {
            if contains_id(stroke_id) || !stroke_ids.insert(stroke_id) {
                return Err(format!("Duplicate stroke ID '{stroke_id}'."));
            }
        }
        let start = commands.len();
        commands.extend(compile_events_dims(
            std::slice::from_ref(event),
            &mut tile,
            None,
            dims,
        )?);
        marks.extend(StrokeMark::new(
            index,
            event,
            start..commands.len(),
            dims,
            tile,
        ));
        if commands.len() >= MAX_COMMANDS {
            return Err(format!(
                "Batch exceeds {} paint commands. Split the pass into smaller batches.",
                MAX_COMMANDS - 1
            ));
        }
    }
    for event in events.iter_mut() {
        if let RecordedEvent::Stroke { group, .. } = event {
            group.get_or_insert_with(|| name.to_owned());
        }
    }

    Ok((commands, marks))
}

fn validate_batch_event(event: &RecordedEvent, dims: CanvasDims) -> Result<usize, String> {
    let valid_recipe = |recipe: &[f32; 8]| {
        recipe.iter().all(|v| (0.0..=1.0).contains(v)) && recipe.iter().any(|v| *v > 0.0)
    };
    let valid_slot = |slot: usize| slot < crate::workbench::CUSTOM_JAR_COUNT;
    let bounds = |surface| match surface {
        SurfaceKind::Canvas => dims.canvas_bounds(),
        SurfaceKind::Palette => dims.palette_bounds(),
    };
    match event {
        RecordedEvent::Stroke {
            surface,
            diameter,
            angle_deg,
            samples,
            ink,
            charcoal,
            erase,
            ..
        } => {
            if *ink || *charcoal || *erase {
                return Err("Paint batches support oil strokes only.".into());
            }
            if samples.is_empty() || samples.len() > MAX_BATCH_SAMPLES {
                return Err(format!("Stroke requires 1 to {MAX_BATCH_SAMPLES} samples."));
            }
            if !(1.0..=512.0).contains(diameter) || !angle_deg.is_finite() {
                return Err("Stroke diameter must be 1 to 512 px and angle must be finite.".into());
            }
            let [_, _, width, height] = bounds(*surface);
            if samples.iter().any(|s| {
                !(0.0..width as f32).contains(&s.x)
                    || !(0.0..height as f32).contains(&s.y)
                    || !(0.0..=1.0).contains(&s.pressure)
                    || s.angle_deg.is_some_and(|angle| !angle.is_finite())
            }) {
                return Err("Stroke samples must lie inside the surface and have a pressure of 0 to 1 and finite angles.".into());
            }
            let mut length = 0.0;
            for pair in samples.windows(2) {
                if pair[0].timestamp_ms > pair[1].timestamp_ms {
                    return Err("Stroke sample timestamps must be nondecreasing.".into());
                }
                length += (pair[0].x - pair[1].x).hypot(pair[0].y - pair[1].y);
            }
            if length > 8192.0 {
                return Err("Stroke path exceeds 8,192 px. Split it into shorter strokes.".into());
            }
            return Ok(samples.len());
        }
        RecordedEvent::Service { action, .. } => {
            let valid = match action {
                ServiceAction::Load { tube } | ServiceAction::Dip { tube } => *tube < 8,
                ServiceAction::DipCustom { slot, .. } => valid_slot(*slot),
                ServiceAction::DipMetal { .. } => true,
                ServiceAction::DipRack { slot, .. } => *slot < crate::cabinet::PIGMENTS.len(),
                ServiceAction::CleanLane { .. } => true,
                ServiceAction::Wipe { fraction } => (0.0..=1.0).contains(fraction),
            };
            if !valid {
                return Err("Invalid brush service slot, tube, or wipe fraction.".into());
            }
        }
        RecordedEvent::SetMix { recipe, .. } if valid_recipe(recipe) => {}
        RecordedEvent::SetMix { .. } => {
            return Err("Mixture requires nonnegative pigment ratios of 0 to 1 with at least one positive ratio.".into());
        }
        RecordedEvent::SaveSwatch {
            slot,
            surface,
            x,
            y,
        } => {
            let [_, _, width, height] = bounds(*surface);
            if !valid_slot(*slot) || *x >= width || *y >= height {
                return Err("Invalid swatch slot or sample coordinates.".into());
            }
        }
        RecordedEvent::RemoveSwatch { slot } if valid_slot(*slot) => {}
        RecordedEvent::Clear { .. } | RecordedEvent::DryCanvas | RecordedEvent::AutoFlow { .. } => {
        }
        _ => return Err("Event is unsupported in an undoable oil paint batch.".into()),
    }
    Ok(0)
}

pub(crate) fn capture_bounds(
    dims: CanvasDims,
    out: &Path,
    surface: CaptureSurface,
    region: Option<CaptureRegion>,
    max_edge: Option<u32>,
) -> Result<[u32; 4], String> {
    if !out
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
    {
        return Err("Capture output must have a .png extension.".into());
    }
    if max_edge == Some(0) {
        return Err("max_edge must be positive.".into());
    }
    let [origin_x, origin_y, width, height] = match surface {
        CaptureSurface::Canvas => dims.canvas_bounds(),
        CaptureSurface::Palette => dims.palette_bounds(),
    };
    let CaptureRegion {
        x,
        y,
        width: w,
        height: h,
    } = region.unwrap_or(CaptureRegion {
        x: 0,
        y: 0,
        width,
        height,
    });
    if w == 0 || h == 0 || x.saturating_add(w) > width || y.saturating_add(h) > height {
        return Err(format!(
            "Capture region must be nonempty and inside {width} x {height}."
        ));
    }
    Ok([x + origin_x, y + origin_y, w, h])
}

pub(crate) fn write_capture(
    out: &Path,
    surface: CaptureSurface,
    [x, atlas_y, w, h]: [u32; 4],
    canvas: CanvasDims,
    max_edge: Option<u32>,
    pixels: Vec<u8>,
) -> Result<serde_json::Value, String> {
    let y = atlas_y
        - match surface {
            CaptureSurface::Canvas => 0,
            CaptureSurface::Palette => canvas.height,
        };
    let source = CanvasDims {
        width: w,
        height: h,
    };
    let dims = gpu::fit_within(source, max_edge);
    let pixels = if dims == source {
        pixels
    } else {
        gpu::downsample_rgba(&pixels, source, dims)
    };
    if let Some(parent) = out.parent().filter(|path| !path.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    gpu::write_png_sized(out, &pixels, dims, true)?;
    Ok(serde_json::json!({
        "out": out, "surface": surface, "bounds": [x, y, w, h],
        "width": dims.width, "height": dims.height
    }))
}

pub fn run_stdio() -> Result<(), String> {
    let mut session = ServeSession::new()?;
    // Keep the single GPU owner responsive to the recovery timer while stdin is idle.
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    loop {
        let line = if let Some(wait) = session.recovery_wait() {
            if wait.is_zero() {
                if let Err(e) = session.snapshot() {
                    eprintln!("Autosave failed: {e}");
                }
                continue;
            }
            match rx.recv_timeout(wait) {
                Ok(line) => line,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => break,
            }
        } else {
            match rx.recv() {
                Ok(line) => line,
                Err(_) => break,
            }
        }
        .map_err(|e| e.to_string())?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut resp = match serde_json::from_str::<ServeRequest>(trimmed) {
            Ok(req) => session.handle_request(req),
            Err(err) => ServeResponse::err(format!("Invalid request JSON: {err}")),
        };
        if let Some(e) = &resp.error {
            resp.details = Some(diagnostics::details(trimmed, e));
        }
        let json = serde_json::to_string(&resp).map_err(|e| e.to_string())?;
        writeln!(out, "{json}").map_err(|e| e.to_string())?;
        out.flush().map_err(|e| e.to_string())?;
    }
    if session.recovery_wait().is_some() {
        session.snapshot()?;
    }
    let _ = writeln!(
        std::io::stderr(),
        "Studio session ended normally (end of input)."
    );
    Ok(())
}

fn material_values(profile: Option<[f32; 2]>) -> Option<crate::paint_material::PaintMaterial> {
    profile.map(
        |[reflection_strength, roughness]| crate::paint_material::PaintMaterial {
            reflection_strength: reflection_strength.clamp(0.0, 1.0),
            roughness: roughness.clamp(0.0, 1.0),
        },
    )
}

pub(crate) fn pixel_inspection(
    x: u32,
    y: u32,
    d: &crate::notes::GpuDiagnostics,
) -> serde_json::Value {
    serde_json::json!({
        "x": x,
        "y": y,
        "srgb": d.display_srgb,
        "wet_channels": d.wet_channels,
        "dry_channels": d.dry_channels,
        "wet_total": d.wet_total,
        "dry_total": d.dry_total,
        "hiding_ratio_pct": d.optical.wet_layer_hiding_ratio_pct,
        "wet_material": material_values(d.wet_sheen),
        "dry_material": material_values(d.dry_sheen),
        "surface_material": material_values(d.surface_sheen),
    })
}

#[cfg(all(test, windows))]
mod lettering_tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn lettering_on_dx12_can_edit_delete_and_undo() {
        let mut s = ServeSession::new().unwrap();
        fn call(s: &mut ServeSession, v: Value) -> Result<Value, String> {
            s.handle_inner(serde_json::from_value(v).unwrap())
        }
        fn pixels(s: &ServeSession) -> Vec<u8> {
            s.paint.readback_project_bytes(&s.device, &s.queue).unwrap()
        }
        call(
            &mut s,
            json!({"op":"set_canvas_size","width":384,"height":256}),
        )
        .unwrap();
        let blank = pixels(&s);
        let rev = s.revision;
        let style = json!({"text":"Rain","size":62,"x":48,"y":52,"outline":2,"shadow":[3,5]});
        call(&mut s, json!({"op":"measure_text","style":style})).unwrap();
        assert!(call(
            &mut s,
            json!({"op":"add_text","style":{"text":"A","x":-500}})
        )
        .is_err());
        assert_eq!(rev, s.revision);
        let placed = call(
            &mut s,
            json!({"op":"paint_text","style":style,"expected_revision":rev}),
        )
        .unwrap();
        let original = pixels(&s);
        assert!(original != blank);
        let idx = placed["index"].clone();
        assert!(call(
            &mut s,
            json!({"op":"delete_text","index":idx,"expected_revision":rev})
        )
        .is_err());
        call(&mut s, json!({"op":"edit_text","index":idx,"style":style})).unwrap();
        let flat = pixels(&s);
        assert!(flat != original);
        call(&mut s, json!({"op":"delete_text","index":idx})).unwrap();
        assert!(pixels(&s) == blank);
        call(&mut s, json!({"op":"undo_strokes"})).unwrap();
        assert!(pixels(&s) == flat);
        call(&mut s, json!({"op":"undo_strokes"})).unwrap();
        assert!(pixels(&s) == original);
        let list = call(&mut s, json!({"op":"list_text"})).unwrap();
        assert_eq!(list["labels"][0]["style"]["relief"], 3.0);
    }
}
