#![cfg_attr(not(test), windows_subsystem = "windows")]

mod agent_cli;
mod agent_skill;
mod audio;
mod benchmark;
mod brush_compare;
mod cabinet;
mod camera;
mod codex_chat;
mod color_mix;
mod document;
mod film_export;
mod frames_panel;
mod gif_export;
mod gpu;
mod html_viewer;
mod in_betweens;
mod inspection;
mod lens;
mod live_agent;
mod move_tool;
mod notes;
mod paint_material;
mod pen;
mod pigment;
mod pigment_sheen;
mod plates;
mod plates_panel;
mod production;
mod project;
mod recent_paintings;
mod recording;
mod serve;
mod shader_cache;
mod shader_progress;
mod splatter;
#[cfg(windows)]
mod startup_splash;
mod stroke;
mod stroke_move;
mod stroke_parts;
mod studio_style;
mod texture_set;
mod updates;
mod window_placement;
mod workbench;
mod workbench_art;
mod workflows;

#[cfg(test)]
mod tests;

use egui::{Color32, Pos2, Rect};
use gpu::{Brush, BrushService, Command, Dab, PaintGpu, Surface, MAX_COMMANDS, SIDE};
use pen::{PenInput, Phase};
use recording::{RecordedEvent, RecordedSample, Recording};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{mpsc::Receiver, Arc},
    time::{Duration, Instant},
};
use stroke::{Sample, Source, Stroke};
use window_placement::WindowPlacement;
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition},
    event::{ElementState, MouseButton, MouseScrollDelta, Touch, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

const UHD_MIXING_MATRIX: &str = include_str!("../demos/uhd-mixing-matrix.json");

type ExportResult = Receiver<Result<PathBuf, String>>;

#[allow(clippy::large_enum_variant)]
enum PendingExport {
    Image(PathBuf, gpu::ExportKind),
    Html(PathBuf),
    Gif(PathBuf, gif_export::Options),
    Palette(PathBuf),
    Project(PathBuf),
}

enum DocumentAction {
    New(gpu::CanvasDims),
    OpenDialog,
    Open(PathBuf),
    Demo,
    UhdDemo,
    Update,
    Exit,
}

enum PendingReadback {
    Image(PathBuf, wgpu::Buffer, bool),
    Html(PathBuf, html_viewer::View, [wgpu::Buffer; 4]),
    Gif(PathBuf, gif_export::Settings, Vec<wgpu::Buffer>),
    Palette(PathBuf, wgpu::Buffer, [bool; workbench::CUSTOM_JAR_COUNT]),
    Project(
        PathBuf,
        project::ProjectMeta,
        Result<gpu::ProjectPaint, String>,
    ),
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let discovery = agent_cli::handles(&args[1..]);
    let is_cli = discovery
        || args.iter().any(|arg| {
            arg == "--benchmark"
                || arg == "--benchmark-knife"
                || arg == "--benchmark-flat"
                || arg == "--benchmark-filbert"
                || arg == "--benchmark-fan"
                || arg == "--benchmark-mop"
                || arg == "--notes"
                || arg == "--note-done"
                || arg == "--inspect-pixel"
                || arg == "--clear-done-notes"
                || arg == "--render"
                || arg == "--batch"
                || arg.starts_with("--production")
                || arg == "--export-palette"
                || arg == "--serve"
                || arg == "--compile-shaders"
                || arg == "--compare-brushes"
        });
    #[cfg(windows)]
    if is_cli {
        unsafe {
            windows_sys::Win32::System::Console::AttachConsole(
                windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
            );
        }
    }

    if args.get(1).is_some_and(|a| a.starts_with("--production")) {
        return match production::command(&args[1..]) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("Production: {e}");
                std::process::ExitCode::FAILURE
            }
        };
    }

    if discovery {
        return agent_cli::run(&args[1..]);
    }

    if args.iter().any(|arg| arg == "--notes") {
        let notes_list = notes::read(&notes::default_path());
        println!(
            "{}",
            serde_json::to_string_pretty(&notes_list).unwrap_or_default()
        );
        return std::process::ExitCode::SUCCESS;
    }

    if let Some(pos) = args.iter().position(|arg| arg == "--note-done") {
        if let Some(id_str) = args.get(pos + 1) {
            if let Ok(id) = id_str.parse::<u32>() {
                if notes::set_done(&notes::default_path(), id, true) {
                    println!("Marked note #{} as done.", id);
                    return std::process::ExitCode::SUCCESS;
                } else {
                    eprintln!("Note #{} not found.", id);
                    return std::process::ExitCode::FAILURE;
                }
            }
        }
    }

    if args.iter().any(|arg| arg == "--clear-done-notes") {
        let count = notes::clear_done(&notes::default_path());
        println!("Cleared {} done note(s).", count);
        return std::process::ExitCode::SUCCESS;
    }

    if let Some(pos) = args.iter().position(|arg| arg == "--render") {
        let Some(rec_path) = args.get(pos + 1).map(PathBuf::from) else {
            eprintln!("Usage: --render <recording.json> --out <output.png> [--mode color|transparent|height|normal|albedo|roughness|specular] [--underlayer <img.png>] [--bit-depth 8|16]");
            return std::process::ExitCode::FAILURE;
        };
        let out_path = args
            .iter()
            .position(|a| a == "--out")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("render.png"));
        let mode_str = args
            .iter()
            .position(|a| a == "--mode")
            .and_then(|i| args.get(i + 1))
            .map(String::as_str)
            .unwrap_or("color");
        let underlayer_path = args
            .iter()
            .position(|a| a == "--underlayer")
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from);
        let smooth_height = args.iter().any(|a| a == "--smooth-height");
        let export_bits = match args
            .iter()
            .position(|a| a == "--bit-depth")
            .and_then(|i| args.get(i + 1))
            .map(|value| value.parse::<u32>())
            .transpose()
            .map_err(|_| "Unknown --bit-depth. Expected 8 or 16.".to_string())
            .and_then(recording::parse_bit_depth)
        {
            Ok(bits) => bits,
            Err(err) => {
                eprintln!("{err}");
                return std::process::ExitCode::FAILURE;
            }
        };
        let normal_conv = args
            .iter()
            .position(|a| a == "--normal-convention")
            .and_then(|i| args.get(i + 1))
            .map(String::as_str)
            .unwrap_or("dx");
        let gl_normals = match normal_conv {
            "dx" => false,
            "gl" => true,
            other => {
                eprintln!("Unknown --normal-convention '{other}'. Expected gl or dx.");
                return std::process::ExitCode::FAILURE;
            }
        };
        let modes = match recording::parse_export_modes(mode_str) {
            Ok(m) => m,
            Err(err) => {
                eprintln!("{err}");
                return std::process::ExitCode::FAILURE;
            }
        };
        match recording::render_modes_headless(
            &rec_path,
            &out_path,
            &modes,
            underlayer_path.as_deref(),
            smooth_height,
            gl_normals,
            export_bits,
        ) {
            Ok((events, outputs)) => {
                let out_val = if outputs.len() == 1 {
                    serde_json::json!(outputs[0].1.display().to_string())
                } else {
                    serde_json::json!(outputs
                        .iter()
                        .map(
                            |(m, p)| serde_json::json!({"mode": m, "out": p.display().to_string()})
                        )
                        .collect::<Vec<_>>())
                };
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "out": out_val,
                        "mode": mode_str,
                        "normal_convention": normal_conv,
                        "bit_depth": export_bits,
                        "events": events,
                    })
                );
                return std::process::ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("Headless render failed: {err}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }

    if let Some(pos) = args.iter().position(|arg| arg == "--texture-set") {
        let value_after = |flag: &str| {
            args.iter()
                .position(|a| a == flag)
                .and_then(|i| args.get(i + 1))
                .cloned()
        };
        let (Some(rec_path), Some(out_dir), Some(profile)) = (
            args.get(pos + 1).map(PathBuf::from),
            value_after("--out").map(PathBuf::from),
            value_after("--profile"),
        ) else {
            eprintln!("Usage: --texture-set <recording.json> --out <folder> --profile <{}> [--name <stem>] [--alpha] [--smooth-height]", texture_set::Profile::ALL.map(texture_set::Profile::name).join("|"));
            return std::process::ExitCode::FAILURE;
        };
        let options =
            texture_set::Profile::parse(&profile).map(|profile| texture_set::TextureSetOptions {
                profile,
                name: value_after("--name"),
                alpha: args.iter().any(|a| a == "--alpha"),
                smooth_height: args.iter().any(|a| a == "--smooth-height"),
            });
        match options
            .and_then(|options| recording::texture_set_headless(&rec_path, &out_dir, &options))
        {
            Ok(manifest) => {
                println!(
                    "{}",
                    serde_json::json!({"ok": true, "texture_set": manifest})
                );
                return std::process::ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("Texture set failed: {err}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }

    if let Some(pos) = args.iter().position(|arg| arg == "--export-palette") {
        let Some(out_path) = args.get(pos + 1).map(PathBuf::from) else {
            eprintln!("Usage: --export-palette <output.json|output.gpl>");
            return std::process::ExitCode::FAILURE;
        };
        let entries: Vec<(String, [f32; 8])> = cabinet::PIGMENTS
            .iter()
            .map(|p| (p.name.to_string(), p.recipe))
            .collect();
        match gpu::export_named_palette(&out_path, &entries) {
            Ok(()) => {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "out": out_path.display().to_string(),
                        "count": entries.len(),
                    })
                );
                return std::process::ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("Palette export failed: {err}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }

    if let Some(at) = args.iter().position(|arg| arg == "--compile-shaders") {
        let result = args
            .get(at + 1)
            .ok_or("Usage: pigment-studio-ink --compile-shaders <folder>".to_owned())
            .and_then(|folder| shader_cache::fill(std::path::Path::new(folder)));
        if let Err(err) = result {
            eprintln!("{err}");
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }

    if args.iter().any(|arg| arg == "--serve") {
        if let Err(err) = serve::run_stdio() {
            eprintln!("Serve failed: {err}");
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }

    if let Some(pos) = args.iter().position(|arg| arg == "--compare-brushes") {
        let (Some(manifest), Some(out)) = (args.get(pos + 1), args.get(pos + 2)) else {
            eprintln!("Usage: --compare-brushes <manifest.json> <new-output-directory>");
            return std::process::ExitCode::FAILURE;
        };
        if let Err(err) = brush_compare::run(&PathBuf::from(manifest), &PathBuf::from(out)) {
            eprintln!("Brush comparison failed: {err}");
            return std::process::ExitCode::FAILURE;
        }
        return std::process::ExitCode::SUCCESS;
    }

    if let Some(pos) = args.iter().position(|arg| arg == "--batch") {
        let Some(manifest_path) = args.get(pos + 1).map(PathBuf::from) else {
            eprintln!("Usage: --batch <manifest.json>");
            return std::process::ExitCode::FAILURE;
        };
        match recording::render_batch(&manifest_path) {
            Ok(jobs) => {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "rendered": jobs.len(),
                        "jobs": jobs,
                    })
                );
                return std::process::ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("Batch render failed: {err}");
                return std::process::ExitCode::FAILURE;
            }
        }
    }

    if let Some(pos) = args.iter().position(|arg| arg == "--inspect-pixel") {
        if let (Some(xs), Some(ys)) = (args.get(pos + 1), args.get(pos + 2)) {
            if let (Ok(x), Ok(y)) = (xs.parse::<u32>(), ys.parse::<u32>()) {
                let inst = instance();
                if let Ok((device, queue, _)) = pollster::block_on(gpu::device(&inst, None)) {
                    let paint = PaintGpu::new(&device);
                    let diag = paint.sample_diagnostics(&device, &queue, x, y);
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&diag).unwrap_or_default()
                    );
                    return std::process::ExitCode::SUCCESS;
                }
            }
        }
    }

    let benchmark = if args.iter().any(|argument| argument == "--benchmark-knife") {
        Some(Brush::PaletteKnife)
    } else if args.iter().any(|argument| argument == "--benchmark-flat") {
        Some(Brush::Flat)
    } else if args
        .iter()
        .any(|argument| argument == "--benchmark-filbert")
    {
        Some(Brush::Filbert)
    } else if args.iter().any(|argument| argument == "--benchmark-fan") {
        Some(Brush::Fan)
    } else if args.iter().any(|argument| argument == "--benchmark-mop") {
        Some(Brush::SoftMop)
    } else if args.iter().any(|argument| argument == "--benchmark") {
        Some(Brush::Round)
    } else {
        None
    };
    let benchmark_dims = args
        .iter()
        .position(|a| a == "--benchmark-size")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| {
            let (w, h) = s.split_once('x').or_else(|| s.split_once('X'))?;
            Some(gpu::CanvasDims::new(w.parse().ok()?, h.parse().ok()?))
        });
    let benchmark_plates = args
        .iter()
        .position(|a| a == "--benchmark-plates")
        .and_then(|i| args.get(i + 1)?.parse().ok())
        .unwrap_or(0);
    let reference = args
        .iter()
        .position(|a| a == "--reference")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    let replay = args
        .iter()
        .position(|a| a == "--replay")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);
    // Neural gloss is on by default; `--conventional-gloss` opts out.
    let neural_gloss = !args.iter().any(|arg| arg == "--conventional-gloss");
    if let Err(error) = run(
        benchmark.map(|brush| benchmark::Benchmark::new(brush, benchmark_plates)),
        benchmark_dims,
        reference,
        replay,
        None,
        neural_gloss,
    ) {
        eprintln!("{error}");
        if benchmark.is_none() {
            rfd::MessageDialog::new()
                .set_title("Pigment Studio")
                .set_description(error)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

fn run(
    benchmark: Option<benchmark::Benchmark>,
    benchmark_dims: Option<gpu::CanvasDims>,
    reference: Option<PathBuf>,
    replay: Option<PathBuf>,
    open: Option<StartupFile>,
    neural_gloss: bool,
) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let mut app = App {
        benchmark,
        benchmark_dims,
        reference,
        replay,
        open,
        neural_gloss,
        ..Default::default()
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    let update = app.studio.as_mut().and_then(|studio| {
        let staged = studio.installing_update.take()?;
        Some((staged, studio.current_project.take()))
    });
    let error = app.error.take();
    // Free the GPU before the next version needs it.
    drop(app);
    if let Some((staged, painting)) = update {
        return updates::install_and_restart(staged, painting);
    }
    error.map_or(Ok(()), Err)
}

enum StartupFile {
    Project(PathBuf, Box<project::ProjectMeta>, Arc<Vec<u8>>),
    Reference(PathBuf, Arc<Vec<u32>>),
}

fn open_file(path: &std::path::Path) -> Result<(), String> {
    let path = std::path::absolute(path).map_err(|err| err.to_string())?;
    let extension = path.extension().and_then(|ext| ext.to_str());
    let input = (|| match extension {
        Some(ext) if ext.eq_ignore_ascii_case("pigment") => {
            let (meta, bytes) = project::read_project(&path)?;
            Ok(StartupFile::Project(path.clone(), Box::new(meta), bytes))
        }
        Some(ext) if ext.eq_ignore_ascii_case("png") => {
            let pixels = gpu::load_png_as_reference(&path)?;
            Ok(StartupFile::Reference(path.clone(), pixels))
        }
        _ => Err("Expected a .pigment project or .png reference.".to_owned()),
    })()
    .map_err(|err| format!("{}: {err}", path.display()))?;
    run(None, None, None, None, Some(input), false)
}

fn instance() -> wgpu::Instance {
    wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..Default::default()
    })
}

#[derive(Default)]
struct App {
    neural_gloss: bool,
    studio: Option<Studio>,
    error: Option<String>,
    benchmark: Option<benchmark::Benchmark>,
    benchmark_dims: Option<gpu::CanvasDims>,
    reference: Option<PathBuf>,
    replay: Option<PathBuf>,
    open: Option<StartupFile>,
    normal_placement: Option<WindowPlacement>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.studio.is_some() {
            return;
        }
        #[cfg(windows)]
        let splash = self
            .benchmark
            .is_none()
            .then(startup_splash::Splash::show)
            .flatten();
        #[cfg(windows)]
        let progress = splash.as_ref().map(|s| &s.progress);
        #[cfg(not(windows))]
        let progress = None;
        let ref_path = self.reference.take();
        let rep_path = self.replay.take();
        let placement = self.benchmark.is_none().then(WindowPlacement::load);
        let mut attributes = Window::default_attributes()
            .with_title("Pigment Studio")
            .with_window_icon(workbench_art::window_icon())
            .with_inner_size(LogicalSize::new(1160, 840))
            .with_min_inner_size(window_placement::MIN_SIZE)
            .with_active(self.benchmark.is_none())
            .with_visible(false);
        if let Some(placement) = placement {
            attributes = attributes
                .with_inner_size(window_placement::MIN_SIZE)
                .with_position(placement.initial_position());
        }
        let result = event_loop
            .create_window(attributes)
            .map_err(|e| e.to_string())
            .and_then(|window| {
                if let Some(placement) = placement {
                    placement.apply(&window);
                }
                pollster::block_on(Studio::new(Arc::new(window), ref_path, rep_path, progress))
            });
        match result {
            Ok(mut studio) => {
                studio.default_neural_gloss = self.neural_gloss;
                studio.paint.neural_gloss = self.neural_gloss;
                studio.mark_document_clean();
                if self.benchmark.is_none() {
                    studio.updates = Some(updates::Updates::new(studio.window.clone()));
                }
                match self.open.take() {
                    Some(StartupFile::Project(path, meta, bytes)) => {
                        let status = format!("Opened {}", path.display());
                        studio.apply_loaded_project(*meta, bytes, Some(path), status);
                    }
                    Some(StartupFile::Reference(path, pixels)) => {
                        studio.paint.layers.reference_visible = true;
                        studio.paint.layers.reference_opacity = 0.55;
                        studio.commands.push(Command::ImportReference(pixels));
                        studio.status = format!("Loaded reference {}", path.display());
                        studio.codex_reference = Some(path);
                    }
                    None => {}
                }
                let mut rgba = vec![0; 9 * 9 * 4];
                for y in 0..9_i32 {
                    for x in 0..9_i32 {
                        let distance = (x - 4).pow(2) + (y - 4).pow(2);
                        let color = if distance <= 2 {
                            [150, 150, 150, 112]
                        } else if distance <= 8 {
                            [75, 75, 75, 64]
                        } else {
                            [0, 0, 0, 0]
                        };
                        let offset = ((y * 9 + x) * 4) as usize;
                        rgba[offset..offset + 4].copy_from_slice(&color);
                    }
                }
                if let Ok(source) = winit::window::CustomCursor::from_rgba(rgba, 9, 9, 4, 4) {
                    studio.paint_cursor = Some(event_loop.create_custom_cursor(source));
                }
                studio.window.set_visible(true);
                if placement.is_some() {
                    self.normal_placement = WindowPlacement::capture(&studio.window);
                }
                studio.window.request_redraw();
                self.studio = Some(studio);
            }
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(studio) = &mut self.studio else {
            return;
        };
        if studio.window.id() != id {
            return;
        }
        // Someone may keep working while the benchmark runs. Their input would interrupt it.
        if self.benchmark.is_some()
            && matches!(
                &event,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::ModifiersChanged(_)
                    | WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
            )
        {
            return;
        }
        if self.benchmark.is_none()
            && matches!(
                &event,
                WindowEvent::Moved(_)
                    | WindowEvent::Resized(_)
                    | WindowEvent::ScaleFactorChanged { .. }
            )
        {
            self.normal_placement =
                WindowPlacement::capture(&studio.window).or(self.normal_placement);
        }
        let mut redraw = studio.drain_pen();
        #[cfg(windows)]
        if studio.codex_panel
            && studio.codex_run.is_none()
            && studio
                .egui_state
                .egui_ctx()
                .memory(|memory| memory.has_focus(egui::Id::new("codex-prompt")))
            && studio.egui_state.egui_input_mut().modifiers.ctrl
            && matches!(&event, WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat
                && event.logical_key.to_text().is_some_and(|text| text.eq_ignore_ascii_case("v")))
        {
            if let Ok(text) = clipboard_win::get_clipboard_string() {
                studio
                    .egui_state
                    .egui_input_mut()
                    .events
                    .push(egui::Event::Paste(text));
                studio.window.request_redraw();
                return;
            }
        }
        let response = studio.egui_state.on_window_event(&studio.window, &event);
        // Egui also answers yes to the redraw itself, which would never end.
        redraw |= response.repaint && !matches!(event, WindowEvent::RedrawRequested);
        if matches!(
            &event,
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state: ElementState::Released,
                ..
            } | WindowEvent::Touch(Touch {
                phase: TouchPhase::Ended,
                ..
            })
        ) {
            // Egui activates the widget on its next layout. A pen down that
            // follows the click must see the new brush and its queued paint.
            studio.pen_waits_for_ui = true;
        }
        match event {
            WindowEvent::CloseRequested => studio.request_document_action(DocumentAction::Exit),
            WindowEvent::Resized(size) => {
                // The old physical hit region is invalid until layout runs again.
                studio.canvas = None;
                studio.viewport = None;
                studio.pan_drag = None;
                studio.palette = None;
                studio.rag = None;
                studio.pen.surfaces([None; 3], None);
                studio.reset_pen();
                studio.end_stroke();
                if size.width != 0 && size.height != 0 {
                    studio.surface_config.width = size.width;
                    studio.surface_config.height = size.height;
                    studio
                        .surface
                        .configure(&studio.device, &studio.surface_config);
                    studio.drawable = true;
                } else {
                    studio.drawable = false;
                }
                redraw = true;
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                studio.canvas = None;
                studio.viewport = None;
                studio.pan_drag = None;
                studio.palette = None;
                studio.rag = None;
                studio.pen.surfaces([None; 3], None);
                studio.reset_pen();
                studio.end_stroke();
                redraw = true;
            }
            WindowEvent::Focused(false) => {
                studio.pan_drag = None;
                studio.shift_mouse_pan = false;
                studio.shift_pan = false;
                studio.reset_pen();
                studio.end_stroke();
                studio.cursor = None;
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                let shift = state.shift_key()
                    && !state.control_key()
                    && !state.alt_key()
                    && !state.super_key()
                    && !studio.egui_state.egui_ctx().wants_keyboard_input();
                studio.set_shift_pan(shift);
                redraw = true;
            }
            WindowEvent::CursorMoved { position, .. } => {
                studio.cursor = Some(egui::pos2(position.x as f32, position.y as f32));
                if let Some(previous) = studio.pan_drag {
                    let current = egui::pos2(position.x as f32, position.y as f32);
                    studio.pan_drag = Some(current);
                    studio.pan_by(current - previous);
                    redraw = true;
                } else {
                    studio.mouse_move(position);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                studio.pan_drag = None;
                studio.shift_mouse_pan = false;
                studio.pen_pan_last = None;
                if studio
                    .rag_gesture
                    .is_some_and(|(source, _)| source == Source::Mouse)
                {
                    studio.rag_gesture = None;
                }
                studio.cursor = None;
                if studio
                    .stroke
                    .as_ref()
                    .is_some_and(|s| s.source == Source::Mouse)
                {
                    studio.end_stroke();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(position) => (position.y / 60.) as f32,
                };
                if let Some(cursor) = studio.cursor.filter(|point| studio.over_viewport(*point)) {
                    if !studio.zoom_camera(cursor, steps) {
                        studio.zoom_at(cursor, steps);
                    }
                    redraw = true;
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => {
                if state == ElementState::Pressed {
                    if let Some(cursor) = studio.cursor.filter(|point| studio.over_viewport(*point))
                    {
                        studio.end_stroke();
                        studio.pan_drag = Some(cursor);
                    }
                } else {
                    studio.pan_drag = None;
                }
                redraw = true;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if state == ElementState::Released {
                    studio.drop_stroke(Source::Mouse);
                    studio.drop_plate(Source::Mouse);
                    studio.drop_camera(Source::Mouse);
                    if let Some(position) = studio.cursor {
                        studio.wipe_gesture(Source::Mouse, position);
                    }
                    if studio
                        .rag_gesture
                        .is_some_and(|(source, _)| source == Source::Mouse)
                    {
                        studio.rag_gesture = None;
                    }
                }
                if state == ElementState::Pressed {
                    if let Some(pos) = studio.cursor {
                        if studio.shift_pan && studio.over_viewport(pos) {
                            studio.end_stroke();
                            studio.shift_mouse_pan = true;
                            studio.pan_drag = Some(pos);
                        } else {
                            studio.start_stroke(
                                Source::Mouse,
                                pos,
                                studio.mouse_pressure(),
                                studio.elapsed(),
                            );
                        }
                    }
                } else if studio.shift_mouse_pan {
                    studio.shift_mouse_pan = false;
                    studio.pan_drag = None;
                } else if studio
                    .stroke
                    .as_ref()
                    .is_some_and(|s| s.source == Source::Mouse)
                {
                    studio.end_stroke();
                }
            }
            WindowEvent::RedrawRequested => {
                let painting = studio
                    .commands
                    .iter()
                    .any(|command| matches!(command, Command::Dab(_)));
                let measure = painting && self.benchmark.is_some();
                match studio.redraw(measure) {
                    Ok(Some(timing)) => {
                        if let Some(benchmark) = self.benchmark.as_mut() {
                            benchmark.frame(timing);
                        }
                    }
                    Err(error) => {
                        self.error = Some(error);
                        event_loop.exit();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        // A minimized window draws again when it gets its size back.
        if studio.drawable && (redraw || !studio.commands.is_empty()) {
            studio.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(studio) = &mut self.studio else {
            return;
        };
        if studio.drain_pen() {
            studio.window.request_redraw();
        }
        if studio.repaint_at.is_some_and(|due| due <= Instant::now()) {
            studio.repaint_at = None;
            studio.window.request_redraw();
        }
        studio.step_filming();
        studio.poll_agent_attachment();
        studio.poll_codex_chat();
        studio.poll_note_capture();
        if studio.exporting.is_some() {
            let _ = studio.device.poll(wgpu::Maintain::Poll);
            if let Some(result) =
                studio
                    .exporting
                    .as_ref()
                    .and_then(|pending| match pending.try_recv() {
                        Ok(result) => Some(result),
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            Some(Err("The export worker stopped.".into()))
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => None,
                    })
            {
                studio.exporting = None;
                if let Some(stamp) = studio.exporting_project.take() {
                    let action = studio.action_after_save.take();
                    if let Ok(path) = &result {
                        studio.document.mark_saved(stamp);
                        studio.current_project = Some(path.clone());
                        studio.recent_paintings.remember(path);
                        studio.title_dirty = None;
                        if action.is_some() {
                            studio.document_action = action;
                        }
                    }
                }
                studio.status = match result {
                    Ok(path) => format!("Exported {}", path.display()),
                    Err(error) => {
                        format!("Export failed. Check the destination and try again. {error}")
                    }
                };
                studio.window.request_redraw();
            }
        }
        if studio
            .updates
            .as_mut()
            .is_some_and(|updates| updates.poll())
        {
            studio.request_document_action(DocumentAction::Update);
        }
        if studio.document_action.is_some() && !studio.document_action_busy() {
            if studio.run_document_action() {
                if self.benchmark.is_none() {
                    if let Some(placement) =
                        WindowPlacement::capture(&studio.window).or(self.normal_placement)
                    {
                        if let Err(error) = placement.save() {
                            eprintln!("Could not save window placement: {error}");
                        }
                    }
                }
                event_loop.exit();
                return;
            }
        }
        studio.refresh_document_title();
        if studio.placement_result.is_some() {
            let _ = studio.device.poll(wgpu::Maintain::Poll);
            if let Some(result) = studio
                .placement_result
                .as_ref()
                .and_then(|pending| match pending.try_recv() {
                    Ok(placed) => Some(placed),
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(None),
                    Err(std::sync::mpsc::TryRecvError::Empty) => None,
                })
            {
                studio.placement_result = None;
                studio.placement_pending = false;
                match (studio.jar_sample.take(), result) {
                    (Some((surface, point)), Some(true)) => studio.fill_jar(surface, point),
                    (Some(_), Some(false)) => {
                        studio.workbench_status = "There is no paint there to fill a jar.".into()
                    }
                    (Some(_), None) => {
                        studio.workbench_status = "Could not check the paint. Try again.".into()
                    }
                    (None, Some(true)) => {
                        studio.end_stroke();
                        studio.snapshot();
                        studio.commands.push(Command::Tubes);
                    }
                    (None, Some(false)) => {
                        studio.workbench_status =
                            "There are not enough adjacent spots. Move paint away or clear the palette.".into()
                    }
                    (None, None) => {
                        studio.workbench_status = "Could not check palette space. Try again.".into()
                    }
                }
                studio.window.request_redraw();
            }
        }
        if self.benchmark.is_some() && !studio.drawable {
            self.error =
                Some("The benchmark needs its window. Run it again without minimizing it.".into());
            event_loop.exit();
            return;
        }
        if let (Some(benchmark), Some(rect)) = (self.benchmark.as_mut(), studio.canvas) {
            if !studio.benchmark_seeded {
                if let Some(dims) = self.benchmark_dims.take() {
                    studio.set_canvas_dims(dims);
                }
                // Every sheet is covered with wet paint, and the brush paints on the top one.
                if !studio.commands.is_empty() || studio.plate_request.is_some() {
                    studio.window.request_redraw();
                    return;
                }
                if studio.plates.infos().count() < benchmark.plates + 1 {
                    if benchmark.laid == benchmark.plates {
                        self.error = Some(format!(
                            "The benchmark could not add a glass plate. {}",
                            studio.workbench_status
                        ));
                        event_loop.exit();
                        return;
                    }
                    benchmark.laid += 1;
                    studio.commands.push(Command::SeedBenchmark);
                    let request = plates::PlateRequest::Add {
                        name: None,
                        above: None,
                    };
                    studio.plate_request = Some((request, None));
                    studio.window.request_redraw();
                    return;
                }
                studio.brush = benchmark.brush;
                studio.workbench.sizes[studio.brush.size_index()] = 64.;
                studio.commands.extend([
                    Command::SeedBenchmark,
                    Command::Service(studio.brush, BrushService::Load(0)),
                ]);
                studio.benchmark_seeded = true;
                studio.window.request_redraw();
                return;
            }
            let now = Instant::now();
            for (i, point, pressure, time) in benchmark.ready_samples(now) {
                let physical =
                    rect.min + egui::vec2(point.x * rect.width(), point.y * rect.height());
                if i == 0 {
                    studio.start_stroke(Source::Pen, physical, pressure, time);
                } else {
                    studio.move_stroke(Source::Pen, physical, pressure, time);
                }
            }
            if benchmark.finished(now) {
                studio.end_stroke();
                if studio.commands.is_empty() {
                    self.error = benchmark.report().err();
                    event_loop.exit();
                    return;
                }
            }
            if !studio.commands.is_empty() {
                studio.window.request_redraw();
            }
            let deadline = benchmark
                .next_deadline()
                .max(now + Duration::from_millis(1));
            event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            return;
        }
        let ink_held = studio.stroke.as_ref().is_some_and(Stroke::ink_is_held);
        let ink_wet = studio.paint.ink_is_wet();
        let can_animate = studio.drawable
            && studio.action_after_save.is_none()
            && studio.document_action.is_none()
            && studio.confirm_document_action.is_none();
        let ink_animating = can_animate && (ink_held || ink_wet);
        let gravity_animating = can_animate && studio.gravity.enabled;
        let now = Instant::now();
        if ink_animating && now >= studio.next_ink_step {
            studio.next_ink_step = now + Duration::from_millis(16);
            if let Some(stroke) = studio.stroke.as_mut().filter(|_| ink_held) {
                stroke.dwell(now, &mut studio.commands);
            }
            if ink_wet {
                studio.commands.push(Command::AdvanceInk);
            }
            if !studio.commands.is_empty() {
                studio.window.request_redraw();
            }
        }
        if gravity_animating && now >= studio.next_gravity_step {
            studio.next_gravity_step = now + Duration::from_millis(16);
            let strength = studio.gravity.strength;
            let viscosity = studio.gravity.viscosity;
            let angle_deg = studio.gravity.angle_deg;
            studio.commands.push(Command::AdvanceGravity {
                strength,
                viscosity,
                angle_deg,
            });
            match studio.recording.events.last_mut() {
                Some(RecordedEvent::GravityStep {
                    strength: s,
                    viscosity: v,
                    angle_deg: a,
                    steps,
                }) if (*s - strength).abs() < 1e-4
                    && (*v - viscosity).abs() < 1e-4
                    && (*a - angle_deg).abs() < 1e-4 =>
                {
                    *steps = steps.saturating_add(1);
                }
                _ => {
                    studio.recording.events.push(RecordedEvent::GravityStep {
                        strength,
                        viscosity,
                        angle_deg,
                        steps: 1,
                    });
                }
            }
            studio.window.request_redraw();
        }
        let previewing = can_animate && studio.show_gif_export && studio.gif_preview.playing;
        if previewing && now >= studio.gif_preview.next {
            let preview = &mut studio.gif_preview;
            let delay = Duration::from_millis(u64::from(studio.gif_options.delay_cs) * 10);
            let steps = 1 + now.duration_since(preview.next).as_millis() / delay.as_millis();
            preview.frame = (preview.frame + steps as usize) % studio.gif_options.frames();
            preview.next += delay * steps.min(u32::MAX as u128) as u32;
            studio.window.request_redraw();
        }
        if can_animate {
            studio.advance_film(now);
        }
        let polling = studio.exporting.is_some()
            || studio.film_is_busy()
            || studio.saving_note.is_some()
            || studio.agent_attachment.is_some()
            || studio.codex_run.is_some()
            || studio.agent_capture.is_some()
            || studio.placement_result.is_some()
            || ink_animating
            || gravity_animating
            || studio.stroke.is_some()
            || !studio.commands.is_empty();
        if studio
            .dry_notice_until
            .is_some_and(|deadline| deadline <= now)
        {
            studio.dry_notice_until = None;
            studio.window.request_redraw();
        }
        event_loop.set_control_flow(if polling {
            ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(8))
        } else if let Some(deadline) = studio
            .dry_notice_until
            .into_iter()
            .chain(studio.repaint_at)
            .chain(previewing.then_some(studio.gif_preview.next))
            .chain(studio.film.next.filter(|_| can_animate))
            .min()
        {
            ControlFlow::WaitUntil(deadline)
        } else {
            ControlFlow::Wait
        });
    }
}

#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct GravitySettings {
    enabled: bool,
    strength: f32,
    viscosity: f32,
    angle_deg: f32,
}

impl Default for GravitySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            strength: 1.0,
            viscosity: 1.0,
            angle_deg: 90.0,
        }
    }
}

type CaptureCompletion = (
    Receiver<Result<Vec<u8>, String>>,
    std::sync::mpsc::SyncSender<Result<Vec<u8>, String>>,
);

const DRY_CANVAS_LABEL: &str = "Dry canvas";

struct UndoMark {
    event_count: usize,
    label: Option<&'static str>,
    moved: Option<move_tool::MoveUndo>,
}

struct Studio {
    // The subclass is removed before this type releases its window handles.
    pen: PenInput,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    paint: PaintGpu,
    renderer: egui_wgpu::Renderer,
    egui_state: egui_winit::State,
    texture_id: egui::TextureId,
    /// The canvas with all glass plates, if there are any.
    stack_texture: Option<egui::TextureId>,
    plates: plates::Plates<plates_panel::WindowPlate>,
    slide_tool: plates_panel::SlideTool,
    film: frames_panel::FilmPanel,
    plate_request: Option<(plates::PlateRequest, Option<live_agent::PlateReply>)>,
    drawable: bool,
    /// When egui wants its next frame, for example to blink a text cursor.
    repaint_at: Option<Instant>,
    canvas: Option<Rect>,
    viewport: Option<Rect>,
    canvas_projection: Option<CanvasProjection>,
    view: CanvasView,
    pan_drag: Option<Pos2>,
    shift_pan: bool,
    shift_mouse_pan: bool,
    pen_pan_last: Option<Pos2>,
    pen_pan_requires_lift: bool,
    cursor: Option<Pos2>,
    paint_cursor: Option<winit::window::CustomCursor>,
    stroke: Option<Stroke>,
    palette: Option<Rect>,
    palette_clip: Option<Rect>,
    overlay: Option<Rect>,
    rag: Option<Rect>,
    rag_gesture: Option<(Source, Pos2)>,
    rag_stain: Option<egui::Vec2>,
    pen_waits_for_ui: bool,
    selected_dossier: Option<&'static cabinet::PigmentDef>,
    /// Open rack sheen menu: the pigment and its chip's rectangle in logical points.
    sheen_menu: Option<(&'static cabinet::PigmentDef, Rect)>,
    pigment_sheen: pigment_sheen::PigmentSheenSettings,
    brush: Brush,
    auto_follow: bool,
    flat_dip_lane: Option<gpu::BrushLane>,
    workbench: workbench::Workbench,
    compact_pigments: bool,
    reveal_jar: Option<usize>,
    /// A check of the paint is under way, for new dabs or for `jar_sample`.
    placement_pending: bool,
    /// The paint that goes into the next jar once the check finds some there.
    jar_sample: Option<(Surface, [u32; 2])>,
    placement_result: Option<Receiver<Option<bool>>>,
    workbench_status: String,
    agent_attachment: Option<live_agent::Attachment>,
    pending_agent: Option<(String, std::sync::mpsc::SyncSender<Result<(), String>>)>,
    cancel_agent_after_pass: bool,
    agent_readback: Option<Receiver<Result<Vec<u8>, String>>>,
    load_readback: Option<Receiver<Result<Vec<u8>, String>>>,
    last_load_readback: Instant,
    agent_status: String,
    agent_capture: Option<CaptureCompletion>,
    codex_panel: bool,
    codex_exe: Option<PathBuf>,
    codex_reference: Option<PathBuf>,
    codex_prompt: String,
    codex_transcript: String,
    codex_preview: Option<egui::TextureHandle>,
    codex_run: Option<codex_chat::Run>,
    benchmark_seeded: bool,
    ink_selected: bool,
    splatter_selected: bool,
    splatter: splatter::SplatterSettings,
    charcoal_erase: bool,
    charcoal_size: f32,
    next_ink_step: Instant,
    gravity: GravitySettings,
    gif_preview: gif_export::Preview,
    next_gravity_step: Instant,

    notes: Vec<notes::Note>,
    pending_note: Option<(Pos2, String)>,
    saving_note: Option<Receiver<Result<notes::Note, String>>>,
    adapter_info: wgpu::AdapterInfo,
    note_tool: bool,
    move_tool: move_tool::MoveTool,
    notes_manager_open: bool,
    show_shortcuts: bool,
    show_about: bool,
    skill_dialog: Option<agent_skill::SkillDialog>,
    inspection: inspection::Panel,
    show_new_painting: bool,
    show_texture_set: bool,
    show_gif_export: bool,
    gif_options: gif_export::Options,
    texture_set_options: texture_set::TextureSetOptions,
    pending_texture_set: Option<(PathBuf, texture_set::TextureSetOptions)>,
    show_fps_hud: bool,
    workbench_visible: bool,
    paint_ms_ema: f32,
    show_spinning_cursor: bool,
    cursor_spin_phase: f32,
    cursor_spin_last: Instant,
    pending_canvas_w: u32,
    pending_canvas_h: u32,
    active_note_at: Option<Pos2>,
    note_input_text: String,
    selected_note: Option<u32>,

    pressure: f32,
    commands: Vec<Command>,
    replay_queue: VecDeque<Command>,
    loading_uhd_demo: bool,
    recording: Recording,
    active_stroke_samples: Vec<RecordedSample>,
    undo_marks: Vec<UndoMark>,
    dry_notice_until: Option<Instant>,
    gpu_undo_depth: usize,
    restoring_undo: bool,
    current_project: Option<PathBuf>,
    recent_paintings: recent_paintings::RecentPaintings,
    document: document::DocumentState,
    default_neural_gloss: bool,
    title_dirty: Option<bool>,
    document_action: Option<DocumentAction>,
    confirm_document_action: Option<DocumentAction>,
    discard_confirmed: bool,
    action_after_save: Option<DocumentAction>,
    exporting_project: Option<document::SaveStamp>,
    export_path: Option<PendingExport>,
    exporting: Option<ExportResult>,
    updates: Option<updates::Updates>,
    installing_update: Option<pigment_update::Staged>,
    status: String,
    started: Instant,
}

impl Studio {
    async fn new(
        window: Arc<Window>,
        reference_path: Option<PathBuf>,
        replay_path: Option<PathBuf>,
        progress: Option<&shader_progress::Progress>,
    ) -> Result<Self, String> {
        let instance = instance();
        let surface = instance.create_surface(window.clone()).map_err(|e| {
            format!("Could not open the GPU canvas. Check your graphics driver. {e}")
        })?;
        let (device, queue, adapter) = gpu::device(&instance, Some(&surface)).await?;
        let size = window.inner_size();
        let mut surface_config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("This Direct3D 12 adapter cannot present to the app window.")?;
        let capabilities = surface.get_capabilities(&adapter);
        if capabilities.usages.contains(wgpu::TextureUsages::COPY_SRC) {
            surface_config.usage |= wgpu::TextureUsages::COPY_SRC;
        }
        if let Some(format) = capabilities.formats.iter().find(|format| !format.is_srgb()) {
            surface_config.format = *format;
        }
        // Mailbox presents the latest completed stroke without building a
        // FIFO backlog when pen samples arrive faster than screen refresh.
        if capabilities
            .present_modes
            .contains(&wgpu::PresentMode::Mailbox)
        {
            surface_config.present_mode = wgpu::PresentMode::Mailbox;
        }
        device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(&device, &surface_config);
        let mut paint = PaintGpu::with_progress(&device, SIDE, SIDE, progress);
        let mut renderer = shader_progress::track(progress, shader_progress::UI, || {
            egui_wgpu::Renderer::new(&device, surface_config.format, None, 1, false)
        });
        let texture_id = renderer.register_native_texture(
            &device,
            &paint.display_view(),
            wgpu::FilterMode::Linear,
        );
        if let Some(error) = device.pop_error_scope().await {
            return Err(format!("The GPU could not initialize the paint shaders. Update your graphics driver and restart.\n{error}"));
        }
        let ctx = egui::Context::default();
        studio_style::apply(&ctx);
        let egui_state = egui_winit::State::new(
            ctx,
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        let pen = PenInput::attach(&window)?;
        let mut commands = vec![Command::Initialize];
        for (slot, p) in cabinet::PIGMENTS.iter().enumerate() {
            commands.push(Command::EquipRack(slot, p.recipe));
        }
        let mut workbench = workbench::Workbench::default();
        let pigment_sheen = pigment_sheen::PigmentSheenSettings::load();
        paint.rack_sheen = cabinet::PIGMENTS
            .iter()
            .map(|p| {
                let v = pigment_sheen.level(p).render_values();
                [v.reflection_strength, v.roughness]
            })
            .collect();
        paint.lighting = workbench.lighting;

        let mut recording = Recording::default();
        let mut replay_queue = VecDeque::new();
        if let Some(ref_p) = reference_path {
            if let Ok(words) = gpu::load_png_as_reference(&ref_p) {
                paint.layers.reference_visible = true;
                paint.layers.reference_opacity = 0.55;
                commands.push(Command::ImportReference(words));
            }
        }
        if let Some(rep_p) = replay_path {
            if let Ok(text) = recording::read_text(&rep_p) {
                if let Ok(rec) = Recording::parse(&text) {
                    if let Some(lighting) = rec.lighting.clone() {
                        workbench.lighting = lighting.into();
                        paint.lighting = workbench.lighting;
                    }
                    let mut tile_state = rec.tile.unwrap_or(paint.tile);
                    let cmds = recording::compile_events(&rec.events, &mut tile_state);
                    paint.tile = tile_state;
                    replay_queue.extend(cmds);
                    recording = rec;
                }
            }
        }

        Ok(Self {
            pen,
            window,
            surface,
            surface_config,
            device,
            queue,
            paint,
            renderer,
            egui_state,
            texture_id,
            stack_texture: None,
            plates: Default::default(),
            slide_tool: Default::default(),
            film: Default::default(),
            plate_request: None,
            selected_dossier: None,
            sheen_menu: None,
            drawable: true,
            repaint_at: None,
            canvas: None,
            viewport: None,
            canvas_projection: None,
            view: CanvasView::default(),
            pan_drag: None,
            shift_pan: false,
            shift_mouse_pan: false,
            pen_pan_last: None,
            pen_pan_requires_lift: false,
            cursor: None,
            paint_cursor: None,
            stroke: None,
            palette: None,
            palette_clip: None,
            overlay: None,
            rag: None,
            rag_gesture: None,
            rag_stain: None,
            pen_waits_for_ui: false,
            brush: Brush::Round,
            pigment_sheen,
            auto_follow: true,
            flat_dip_lane: None,
            workbench,
            compact_pigments: false,
            reveal_jar: None,
            placement_pending: false,
            jar_sample: None,
            placement_result: None,
            workbench_status: String::new(),
            agent_attachment: None,
            pending_agent: None,
            cancel_agent_after_pass: false,
            agent_readback: None,
            load_readback: None,
            last_load_readback: Instant::now(),
            agent_status: String::new(),
            agent_capture: None,
            codex_panel: false,
            codex_exe: None,
            codex_reference: None,
            codex_prompt: String::new(),
            codex_transcript: String::new(),
            codex_preview: None,
            codex_run: None,
            benchmark_seeded: false,
            ink_selected: false,
            splatter_selected: false,
            splatter: splatter::SplatterSettings::default(),
            charcoal_erase: false,
            charcoal_size: 14.0,
            next_ink_step: Instant::now(),
            gravity: GravitySettings::default(),
            gif_preview: gif_export::Preview::new(),
            next_gravity_step: Instant::now(),
            notes: notes::read(&notes::default_path()),
            pending_note: None,
            saving_note: None,
            adapter_info: adapter.get_info(),
            note_tool: false,
            move_tool: Default::default(),
            notes_manager_open: false,
            show_shortcuts: false,
            show_about: false,
            skill_dialog: None,
            inspection: Default::default(),
            show_new_painting: false,
            show_texture_set: false,
            show_gif_export: false,
            gif_options: gif_export::Options::default(),
            texture_set_options: texture_set::TextureSetOptions {
                profile: texture_set::Profile::Unreal,
                name: None,
                alpha: false,
                smooth_height: false,
            },
            pending_texture_set: None,
            show_fps_hud: false,
            workbench_visible: true,
            paint_ms_ema: 2.0,
            show_spinning_cursor: true,
            cursor_spin_phase: 0.0,
            cursor_spin_last: Instant::now(),
            pending_canvas_w: SIDE,
            pending_canvas_h: SIDE,
            active_note_at: None,
            note_input_text: String::new(),
            selected_note: None,
            pressure: 0.,
            commands,
            replay_queue,
            loading_uhd_demo: false,
            recording,
            active_stroke_samples: Vec::new(),
            undo_marks: Vec::new(),
            dry_notice_until: None,
            gpu_undo_depth: 0,
            restoring_undo: false,
            current_project: None,
            recent_paintings: recent_paintings::RecentPaintings::load(),
            document: document::DocumentState::default(),
            default_neural_gloss: true,
            title_dirty: None,
            document_action: None,
            confirm_document_action: None,
            discard_confirmed: false,
            action_after_save: None,
            exporting_project: None,
            export_path: None,
            exporting: None,
            updates: None,
            installing_update: None,
            status: String::new(),
            started: Instant::now(),
        })
    }

    fn elapsed(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }

    fn over_viewport(&self, point: Pos2) -> bool {
        self.confirm_document_action.is_none()
            && self.viewport.is_some_and(|rect| rect.contains(point))
            && !self.pen.over_window(point)
            && !self.overlay.is_some_and(|rect| rect.contains(point))
    }

    fn update_canvas(&mut self) {
        self.canvas = self.viewport.map(|viewport| self.view.rect(viewport));
        self.canvas_projection = self
            .canvas
            .and_then(|rect| CanvasProjection::tilted(rect, self.paint.canvas_tilt));
        self.update_pen_regions();
    }

    fn update_pen_regions(&self) {
        let visible_canvas = self
            .canvas
            .zip(self.viewport)
            .map(|(canvas, viewport)| {
                self.canvas_projection
                    .map_or(canvas, |projection| projection.bounds())
                    .intersect(viewport)
            })
            .filter(|rect| rect.is_positive());
        self.pen
            .surfaces([visible_canvas, self.palette_clip, self.rag], self.overlay);
    }

    fn pan_by(&mut self, delta: egui::Vec2) {
        if let Some(viewport) = self.viewport {
            self.view.pan_by(viewport, delta);
            self.update_canvas();
        }
    }

    fn zoom_at(&mut self, cursor: Pos2, steps: f32) {
        if steps == 0. || self.pan_drag.is_some() || self.pen_pan_last.is_some() {
            return;
        }
        if let Some(viewport) = self.viewport {
            self.end_stroke();
            self.view.zoom_at(viewport, cursor, steps);
            self.update_canvas();
        }
    }

    /// The point below the pointer that a brush would touch. On the canvas it counts from the
    /// corner of the plate on the easel.
    fn to_surface(&self, surface: Surface, physical: Pos2) -> Option<Pos2> {
        let point = self.point_on(surface, physical)?;
        if surface == Surface::Palette || self.plates.offset() == [0, 0] {
            return Some(point);
        }
        let point = point - self.plate_shift();
        let size = egui::vec2(self.paint.dims.width as f32, self.paint.dims.height as f32);
        let glass = Rect::from_min_size(Pos2::ZERO, size - egui::Vec2::splat(0.001));
        let wrap = self.paint.tile && self.stroke.is_some();
        (wrap || glass.contains(point)).then_some(point)
    }

    /// The point below the pointer, no matter how the plate on the easel slid.
    fn point_on(&self, surface: Surface, physical: Pos2) -> Option<Pos2> {
        if self.pen.over_window(physical)
            || self.overlay.is_some_and(|rect| rect.contains(physical))
        {
            return None;
        }
        let rect = match surface {
            Surface::Canvas => self.canvas.filter(|_| self.over_viewport(physical))?,
            Surface::Palette => self.palette.filter(|_| {
                self.palette_clip
                    .is_some_and(|clip| clip.contains(physical))
            })?,
        };
        let wrap = surface == Surface::Canvas && self.paint.tile && self.stroke.is_some();
        let uv = if let Some(projection) = self
            .canvas_projection
            .filter(|_| surface == Surface::Canvas)
        {
            projection.unproject(physical)?
        } else {
            (physical - rect.min) / rect.size()
        };
        if !wrap && !Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)).contains(uv.to_pos2()) {
            return None;
        }
        let [_, _, w, h] = match surface {
            Surface::Canvas => self.paint.dims.canvas_bounds(),
            Surface::Palette => self.paint.dims.palette_bounds(),
        };
        let point = uv * egui::vec2(w as f32, h as f32);
        if wrap {
            Some(point.to_pos2())
        } else {
            Some(egui::pos2(
                point.x.clamp(0., w as f32 - 0.001),
                point.y.clamp(0., h as f32 - 0.001),
            ))
        }
    }

    fn reset_history(&mut self) {
        self.end_stroke();
        self.reset_pen();
        self.pan_drag = None;
        self.rag_gesture = None;
        self.rag_stain = None;
        self.reveal_jar = None;
        self.replay_queue.clear();
        self.loading_uhd_demo = false;
        self.commands.clear();
        self.undo_marks.clear();
        self.dry_notice_until = None;
        self.workbench.history.clear();
        self.gpu_undo_depth = 0;
        self.restoring_undo = false;
        self.placement_pending = false;
        self.jar_sample = None;
        self.placement_result = None;
        self.paint.clear_undo_history();
        self.move_tool.reset();
        self.plates = Default::default();
        self.slide_tool = Default::default();
        self.film.start_over();
        self.plate_request = None;
        self.paint.drop_coats();
    }

    fn snapshot(&mut self) {
        self.snapshot_with_label(None);
    }

    fn snapshot_with_label(&mut self, label: Option<&'static str>) {
        self.slide_tool.forget_undo();
        let limit = self.paint.dims.max_history();
        if self.undo_marks.len() == limit {
            self.undo_marks.remove(0);
            self.workbench.history.pop_front();
        }
        self.undo_marks.push(UndoMark {
            event_count: self.recording.events.len(),
            label,
            moved: None,
        });
        self.gpu_undo_depth = (self.gpu_undo_depth + 1).min(limit);
        self.workbench.snapshot();
        self.commands.push(Command::Snapshot);
    }

    fn undo_label(&self) -> String {
        if self.can_undo_camera() {
            return "Undo camera".into();
        }
        if self.slide_tool.can_undo() {
            return "Undo slide".into();
        }
        match self.undo_marks.last().and_then(|mark| mark.label) {
            Some(label) => format!("Undo {label}"),
            None => format!("Undo ({})", self.gpu_undo_depth),
        }
    }

    fn perform_undo(&mut self) {
        self.end_stroke();
        self.stop_film();
        self.reset_pen();
        self.rag_gesture = None;
        if self.film_is_busy()
            || self.undo_camera()
            || self.undo_slide()
            || self.plate_request.is_some()
        {
            return;
        }
        if self.restoring_undo || self.gpu_undo_depth == 0 || !self.replay_queue.is_empty() {
            return;
        }
        if self.move_tool.is_busy() {
            // The painting has not changed yet, so stopping is the undo.
            self.set_move_tool(true);
            return;
        }
        if !self.workbench.undo() {
            return;
        }
        self.rag_stain = None;
        self.reveal_jar = None;
        self.workbench_status.clear();
        if let Some(mark) = self.undo_marks.pop() {
            self.recording.events.truncate(mark.event_count);
            if let Some(moved) = mark.moved {
                self.undo_move(moved);
            }
            self.move_tool.undone(mark.event_count);
            if mark.label == Some(DRY_CANVAS_LABEL) {
                self.dry_notice_until = None;
            }
        }
        self.gpu_undo_depth -= 1;
        self.commands.push(Command::Undo);
        self.restoring_undo = true;
    }

    fn place_tubes(&mut self, tubes: [u32; 4]) {
        if self.placement_pending {
            return;
        }
        self.end_stroke();
        self.placement_pending = true;
        self.workbench_status.clear();
        self.commands.push(Command::CheckTubes(tubes));
    }

    #[allow(dead_code)]
    fn dip_brush(&mut self, tube: usize) {
        self.end_stroke();
        self.snapshot();
        let load = &mut self.workbench.session.loads[self.brush.index()];
        *load = (*load + 0.25).min(1.0);
        self.commands
            .push(Command::Service(self.brush, BrushService::Dip(tube)));
    }

    fn dip_from_jar(&mut self, service: BrushService) {
        self.end_stroke();
        self.leave_plate_tools();
        self.snapshot();
        let service = match (self.brush, self.flat_dip_lane, service) {
            (Brush::Flat, Some(lane), BrushService::DipMetal(m, _)) => {
                BrushService::DipMetal(m, Some(lane))
            }
            (Brush::Flat, Some(lane), BrushService::DipRack(slot)) => {
                BrushService::DipRackLane(slot, lane)
            }
            (Brush::Flat, Some(lane), BrushService::DipCustom(slot)) => {
                BrushService::DipCustomLane(slot, lane)
            }
            _ => service,
        };
        let dose = if matches!(
            service,
            BrushService::DipRackLane(..)
                | BrushService::DipCustomLane(..)
                | BrushService::DipMetal(_, Some(_))
        ) {
            self.disable_flat_auto_flow();
            0.25 / 3.0
        } else {
            0.25
        };
        let load = &mut self.workbench.session.loads[self.brush.index()];
        *load = (*load + dose).min(1.0);
        let material = match service {
            BrushService::DipRack(slot) | BrushService::DipRackLane(slot, _) => self
                .paint
                .rack_sheen
                .get(slot)
                .map(|values| crate::paint_material::PaintMaterial {
                    reflection_strength: values[0],
                    roughness: values[1],
                }),
            _ => None,
        };
        self.recording.events.push(RecordedEvent::Service {
            material,
            legacy_reservoir: false,
            brush: self.brush.into(),
            action: service.into(),
        });
        self.commands.push(match material {
            Some(material) => Command::ServiceMaterial(self.brush, service, material.values()),
            None => Command::Service(self.brush, service),
        });
        self.workbench_status.clear();
        self.workbench.session.feed_ready[self.brush.index()] = true;
        if self.workbench.session.auto_flow[self.brush.index()] {
            self.workbench.session.loads[self.brush.index()] = 1.0;
        }
        self.paint.layers.active = gpu::ActiveLayer::Paint;
        self.ink_selected = false;
        self.workbench.sampling = false;
    }

    fn wipe(&mut self, direction: egui::Vec2) {
        let current = self.workbench.session.loads[self.brush.index()];
        if current <= 0.0001 {
            return;
        }
        let target = (current - 0.10).max(0.0);
        let scale = target / current;
        self.end_stroke();
        self.snapshot();
        self.workbench.session.loads[self.brush.index()] = target;
        self.rag_stain = Some(direction.normalized());
        let action = BrushService::RagWipe(scale);
        self.recording.events.push(RecordedEvent::Service {
            material: None,
            legacy_reservoir: false,
            brush: self.brush.into(),
            action: action.into(),
        });
        self.commands.push(Command::Service(self.brush, action));
    }

    // The Flat brush's shared Auto Flow mix would refill or blend the split load.
    fn disable_flat_auto_flow(&mut self) {
        if self.workbench.session.auto_flow[Brush::Flat.index()] {
            self.workbench.session.auto_flow[Brush::Flat.index()] = false;
            self.recording.events.push(RecordedEvent::AutoFlow {
                brush: Brush::Flat.into(),
                enabled: false,
            });
            self.commands.push(Command::AutoFlow(Brush::Flat, false));
        }
    }

    fn clean_flat_lane(&mut self, lane: gpu::BrushLane) {
        self.end_stroke();
        self.snapshot();
        self.disable_flat_auto_flow();
        let action = BrushService::CleanLane(lane);
        self.recording.events.push(RecordedEvent::Service {
            material: None,
            legacy_reservoir: false,
            brush: Brush::Flat.into(),
            action: action.into(),
        });
        self.commands.push(Command::Service(Brush::Flat, action));
    }

    fn clean_brush(&mut self) {
        self.end_stroke();
        self.snapshot();
        self.workbench.session.loads[self.brush.index()] = 0.0;
        let action = BrushService::Wipe(0.0);
        self.recording.events.push(RecordedEvent::Service {
            material: None,
            legacy_reservoir: false,
            brush: self.brush.into(),
            action: action.into(),
        });
        self.commands.push(Command::Service(self.brush, action));
        if self.workbench.session.auto_flow[self.brush.index()] {
            self.recording.events.push(RecordedEvent::AutoFlow {
                brush: self.brush.into(),
                enabled: true,
            });
            self.commands.push(Command::AutoFlow(self.brush, true));
            if self.workbench.session.feed_ready[self.brush.index()] {
                self.workbench.session.loads[self.brush.index()] = 1.0;
            }
        }
    }

    /// Fills a jar once the graphics card has found paint at `point`.
    fn fill_jar_at(&mut self, surface: Surface, point: Pos2) {
        if self.free_jar().is_none() {
            self.workbench.sampling = false;
            self.workbench_status =
                "Custom jar shelf full (64 jars). Empty a jar to make room.".into();
            return;
        }
        self.jar_sample = Some((surface, [point.x as u32, point.y as u32]));
        self.placement_pending = true;
        self.workbench_status.clear();
        self.window.request_redraw();
    }

    fn free_jar(&self) -> Option<usize> {
        self.workbench.session.jars.iter().position(|full| !full)
    }

    fn fill_jar(&mut self, surface: Surface, [x, y]: [u32; 2]) {
        let Some(slot) = self.free_jar() else {
            return;
        };
        self.workbench.sampling = false;
        self.snapshot();
        self.workbench.session.jars[slot] = true;
        self.recording.events.push(RecordedEvent::SaveSwatch {
            slot,
            surface: surface.into(),
            x,
            y,
        });
        self.commands
            .push(Command::SaveSwatch(slot, surface, [x, y]));
        self.reveal_jar = Some(slot);
        let source = match surface {
            Surface::Palette => "palette mixture",
            Surface::Canvas => "canvas color",
        };
        self.workbench_status = format!("Filled Jar {} with {source}.", slot + 1);
        audio::play(audio::Sound::JarClack);
    }

    fn start_stroke(&mut self, source: Source, position: Pos2, pressure: f32, timestamp_ms: u32) {
        if self.pen.over_window(position)
            || self.overlay.is_some_and(|rect| rect.contains(position))
        {
            return;
        }
        if self.confirm_document_action.is_some() {
            return;
        }
        if self.agent_attachment.is_some() {
            self.point_out_stroke(position);
            return;
        }
        self.pen.trace(format_args!(
            "start source={source:?} point={position:?} pressure={pressure} existing={:?}",
            self.stroke.as_ref().map(|s| s.source)
        ));
        if pressure <= 0.0 {
            return;
        }
        if self.restoring_undo || !self.replay_queue.is_empty() || self.move_tool.is_busy() {
            return;
        }
        if self.pan_drag.is_some()
            || self.placement_pending
            || self.stroke.is_some()
            || self.rag_gesture.is_some()
            || self.plate_request.is_some()
        {
            return;
        }
        if self.film_is_moving() {
            // The easel holds another frame than the one that shows.
            if self.point_on(Surface::Canvas, position).is_some() {
                self.stop_film();
            }
            return;
        }
        if self.camera_is_on() && self.point_on(Surface::Canvas, position).is_some() {
            self.grab_camera(source, position);
            return;
        }
        if self.slide_tool.on && self.point_on(Surface::Canvas, position).is_some() {
            self.grab_plate(source, position);
            return;
        }
        if self.rag.is_some_and(|rect| rect.contains(position)) {
            self.rag_gesture = Some((source, position));
            return;
        }
        let (surface, point) = if let Some(point) = self.to_surface(Surface::Palette, position) {
            if self.placement_pending {
                return;
            }
            if self.workbench.sampling {
                self.fill_jar_at(Surface::Palette, point);
                return;
            }
            if self.ink_selected {
                return;
            }
            (Surface::Palette, point)
        } else if let Some(point) = self.to_surface(Surface::Canvas, position) {
            // Notes stay on the canvas when a plate slides.
            let pinned = point + self.plate_shift();
            if self.active_note_at.is_some() {
                if self.note_input_text.trim().is_empty() {
                    self.active_note_at = Some(pinned);
                }
                return;
            }
            if self.move_tool.on {
                self.grab_stroke(source, point);
                return;
            }
            if self.note_tool {
                self.active_note_at = Some(pinned);
                self.selected_note = None;
                self.note_input_text.clear();
                return;
            }
            if self.workbench.sampling {
                self.fill_jar_at(Surface::Canvas, point);
                return;
            }
            if let Some(reason) = self.plate_refuses_tool() {
                self.workbench_status = reason.into();
                self.window.request_redraw();
                return;
            }
            (Surface::Canvas, point)
        } else {
            return;
        };
        self.pressure = pressure;
        self.snapshot();
        let sample = Sample {
            point,
            pressure,
            timestamp_ms,
            angle: None,
        };
        self.active_stroke_samples.clear();
        self.active_stroke_samples.push(RecordedSample {
            x: point.x,
            y: point.y,
            pressure,
            timestamp_ms,
            angle_deg: None,
        });
        self.stroke = Some(
            if self.paint.layers.active == gpu::ActiveLayer::Sketch && surface == Surface::Canvas {
                Stroke::start_charcoal_dims(
                    source,
                    sample,
                    self.charcoal_size,
                    self.charcoal_erase,
                    self.paint.tile,
                    self.paint.dims,
                    &mut self.commands,
                )
            } else if self.ink_selected && surface == Surface::Canvas {
                Stroke::start_ink_dims(
                    source,
                    sample,
                    self.paint.tile,
                    self.paint.dims,
                    &mut self.commands,
                )
            } else if self.splatter_selected && surface == Surface::Canvas {
                Stroke::start_splatter_dims(
                    source,
                    sample,
                    self.brush,
                    self.paint.tile,
                    self.splatter,
                    self.paint.dims,
                    &mut self.commands,
                )
            } else {
                if surface == Surface::Canvas {
                    let dep = (0.0008
                        * (self.workbench.sizes[self.brush.size_index()] / 64.0).clamp(0.4, 2.0)
                        * pressure)
                        .min(0.002);
                    let load = &mut self.workbench.session.loads[self.brush.index()];
                    *load = (*load - dep).max(0.0);
                }
                let load_ratio = self.workbench.session.loads[self.brush.index()];
                Stroke::start_full_dims(
                    source,
                    sample,
                    self.workbench.sizes[self.brush.size_index()],
                    surface,
                    self.brush,
                    self.workbench.angle.to_radians(),
                    self.auto_follow && surface == Surface::Canvas,
                    load_ratio,
                    self.paint.tile,
                    matches!(
                        self.brush,
                        Brush::Round
                            | Brush::PaletteKnife
                            | Brush::Flat
                            | Brush::Filbert
                            | Brush::Fan
                            | Brush::SoftMop
                    ),
                    self.paint.dims,
                    &mut self.commands,
                )
            },
        );
    }

    fn wipe_gesture(&mut self, source: Source, position: Pos2) {
        if self.agent_attachment.is_some() {
            return;
        }
        if let Some((owner, start)) = self.rag_gesture {
            if source == owner
                && position.distance(start) >= 12. * self.window.scale_factor() as f32
            {
                self.wipe(position - start);
            }
        }
    }

    fn move_stroke(&mut self, source: Source, position: Pos2, pressure: f32, timestamp_ms: u32) {
        self.pen.trace(format_args!(
            "move source={source:?} point={position:?} pressure={pressure} existing={:?}",
            self.stroke.as_ref().map(|s| s.source)
        ));
        if self.drag_camera(source, position)
            || self.drag_plate(source, position)
            || self.drag_stroke(source, position)
        {
            return;
        }
        if pressure <= 0.0 {
            self.end_stroke();
            return;
        }
        self.wipe_gesture(source, position);
        let Some(surface) = self
            .stroke
            .as_ref()
            .filter(|stroke| stroke.source == source)
            .map(|stroke| stroke.surface)
        else {
            return;
        };
        let Some(point) = self.to_surface(surface, position) else {
            self.end_stroke();
            return;
        };
        self.pressure = pressure;
        if let Some(stroke) = &mut self.stroke {
            self.active_stroke_samples.push(RecordedSample {
                x: point.x,
                y: point.y,
                pressure,
                timestamp_ms,
                angle_deg: None,
            });
            let before = self.commands.len();
            let surface = stroke.surface;
            stroke.extend(
                Sample {
                    point,
                    pressure,
                    timestamp_ms,
                    angle: None,
                },
                &mut self.commands,
            );
            if !self.ink_selected
                && surface == Surface::Canvas
                && !self.workbench.session.auto_flow[self.brush.index()]
            {
                let dabs = self.commands.len() - before;
                if dabs > 0 {
                    let dep = (0.0008
                        * (self.workbench.sizes[self.brush.size_index()] / 64.0).clamp(0.4, 2.0)
                        * pressure)
                        .min(0.002);
                    let load = &mut self.workbench.session.loads[self.brush.index()];
                    *load = (*load - dabs as f32 * dep).max(0.0);
                }
            }
        }
    }

    fn end_stroke(&mut self) {
        self.pen.trace(format_args!(
            "end source={:?}",
            self.stroke.as_ref().map(|s| s.source)
        ));
        self.rag_gesture = None;
        self.move_tool.cancel_drag();
        if let Some(stroke) = self.stroke.take() {
            let before = self.commands.len();
            let surface = stroke.surface;
            let is_charcoal =
                self.paint.layers.active == gpu::ActiveLayer::Sketch && surface == Surface::Canvas;
            let ink = !is_charcoal
                && (stroke.ink_is_held() || (self.ink_selected && surface == Surface::Canvas));
            let auto_follow = stroke.follows_path();
            let swept = stroke.sweeps_contact();
            let round_pressure = stroke.has_round_pressure();
            let splatter =
                !is_charcoal && !ink && self.splatter_selected && surface == Surface::Canvas;
            stroke.finish(&mut self.commands);
            if !self.active_stroke_samples.is_empty() {
                let samples = std::mem::take(&mut self.active_stroke_samples);
                if splatter {
                    self.recording.events.push(RecordedEvent::Splatter {
                        id: None,
                        group: None,
                        brush: self.brush.into(),
                        settings: self.splatter,
                        tile: Some(self.paint.tile),
                        samples,
                    });
                } else {
                    self.recording.events.push(RecordedEvent::Stroke {
                        id: None,
                        group: None,
                        legacy_reservoir: false,
                        legacy_sweep: false,
                        surface: surface.into(),
                        brush: self.brush.into(),
                        ink,
                        charcoal: is_charcoal,
                        erase: self.charcoal_erase,
                        diameter: if is_charcoal {
                            self.charcoal_size
                        } else {
                            self.workbench.sizes[self.brush.size_index()]
                        },
                        angle_deg: self.workbench.angle,
                        auto_follow,
                        knife_sweep: swept && self.brush == Brush::PaletteKnife,
                        bristle_sweep: swept && self.brush == Brush::Flat,
                        filbert_sweep: swept && self.brush == Brush::Filbert,
                        fan_sweep: swept && self.brush == Brush::Fan,
                        mop_sweep: swept && self.brush == Brush::SoftMop,
                        directional_mop: false,
                        transfer: None,
                        round_pressure,
                        tile: Some(self.paint.tile && surface == Surface::Canvas),
                        samples,
                    });
                }
            }
            if !self.ink_selected && surface == Surface::Canvas {
                let dabs = self.commands.len() - before;
                if dabs > 0 {
                    let dep = 0.0008
                        * (self.workbench.sizes[self.brush.size_index()] / 64.0).clamp(0.4, 2.0);
                    let load = &mut self.workbench.session.loads[self.brush.index()];
                    *load = (*load - dabs as f32 * dep).max(0.0);
                }
            }
        }
        self.pressure = 0.;
    }
    fn mouse_pressure(&self) -> f32 {
        if self.ink_selected {
            0.87
        } else {
            0.65
        }
    }

    fn mouse_move(&mut self, position: PhysicalPosition<f64>) {
        self.move_stroke(
            Source::Mouse,
            egui::pos2(position.x as f32, position.y as f32),
            self.mouse_pressure(),
            self.elapsed(),
        );
    }

    fn set_shift_pan(&mut self, enabled: bool) {
        if self.shift_pan == enabled {
            return;
        }
        if enabled {
            if self
                .stroke
                .as_ref()
                .is_some_and(|stroke| stroke.surface == Surface::Canvas)
            {
                self.end_stroke();
            }
        } else if self.shift_mouse_pan {
            self.pan_drag = None;
            self.shift_mouse_pan = false;
        }
        self.shift_pan = enabled;
        self.pen_pan_last = None;
        self.pen_pan_requires_lift |= self.pen.has_contact();
        self.pen.track_hover(enabled || self.pen_pan_requires_lift);
    }

    fn pan_with_pen(&mut self, position: Pos2) {
        if self.over_viewport(position) && self.pan_drag.is_none() {
            if let Some(previous) = self.pen_pan_last.replace(position) {
                self.pan_by(position - previous);
            }
        } else {
            self.pen_pan_last = None;
        }
    }

    fn drain_pen(&mut self) -> bool {
        if self.restoring_undo {
            self.pen.reset_contact();
            return false;
        }
        if self.pen_waits_for_ui {
            return false;
        }
        let samples = self.pen.drain();
        for (index, sample) in samples.iter().enumerate() {
            let [x, y] = sample.position;
            let pos = egui::pos2(x, y);
            match sample.phase {
                Phase::Hover => {
                    self.cursor = Some(pos);
                    self.pen_pan_requires_lift = false;
                    self.pen.track_hover(self.shift_pan);
                    if self.shift_pan {
                        self.pan_with_pen(pos);
                    }
                }
                Phase::HoverLeave => self.pen_pan_last = None,
                Phase::UiDown | Phase::UiMove | Phase::UiUp | Phase::UiCancel => {
                    let point = if sample.phase == Phase::UiCancel {
                        egui::pos2(-100_000., -100_000.)
                    } else {
                        (pos.to_vec2() / self.window.scale_factor() as f32).to_pos2()
                    };
                    let input = self.egui_state.egui_input_mut();
                    input.events.push(egui::Event::PointerMoved(point));
                    if sample.phase != Phase::UiMove {
                        input.events.push(egui::Event::PointerButton {
                            pos: point,
                            button: egui::PointerButton::Primary,
                            pressed: sample.phase == Phase::UiDown,
                            modifiers: input.modifiers,
                        });
                    }
                    self.pen
                        .trace(format_args!("UI {:?} point={point:?}", sample.phase));
                    if sample.phase == Phase::UiUp {
                        self.pen_pan_requires_lift = false;
                        self.pen.track_hover(self.shift_pan);
                        // Apply this widget release before a rapid pen-down on canvas.
                        self.pen_waits_for_ui = true;
                        self.pen.defer(&samples[index + 1..]);
                        break;
                    }
                }
                Phase::Down => {
                    self.cursor = Some(pos);
                    if self.shift_pan && self.over_viewport(pos) {
                        self.pen_pan_requires_lift = true;
                        self.pan_with_pen(pos);
                        continue;
                    }
                    if self.pen_pan_requires_lift {
                        continue;
                    }
                    self.start_stroke(Source::Pen, pos, sample.pressure, sample.timestamp_ms);
                }
                Phase::Move => {
                    self.cursor = Some(pos);
                    if self.pen_pan_requires_lift {
                        if self.shift_pan {
                            self.pan_with_pen(pos);
                        }
                        continue;
                    }
                    self.move_stroke(Source::Pen, pos, sample.pressure, sample.timestamp_ms);
                }
                Phase::Up => {
                    self.cursor = Some(pos);
                    self.pen_pan_requires_lift = false;
                    self.pen.track_hover(self.shift_pan);
                    self.wipe_gesture(Source::Pen, pos);
                    self.end_pen_stroke();
                }
                Phase::Cancel => {
                    self.move_tool.cancel_drag();
                    self.pen_pan_last = None;
                    self.end_pen_stroke();
                }
                Phase::MouseCaptureLost => {
                    self.pan_drag = None;
                    self.shift_mouse_pan = false;
                    if self
                        .rag_gesture
                        .is_some_and(|(source, _)| source == Source::Mouse)
                    {
                        self.rag_gesture = None;
                    }
                    if self
                        .stroke
                        .as_ref()
                        .is_some_and(|s| s.source == Source::Mouse)
                    {
                        self.end_stroke();
                    }
                }
            }
        }
        !samples.is_empty()
    }

    fn reset_pen(&mut self) {
        self.pen_waits_for_ui = false;
        self.pen_pan_last = None;
        self.pen_pan_requires_lift = false;
        self.pen.track_hover(self.shift_pan);
        self.pen.reset_contact();
    }

    fn end_pen_stroke(&mut self) {
        self.drop_stroke(Source::Pen);
        self.drop_plate(Source::Pen);
        self.drop_camera(Source::Pen);
        if self
            .rag_gesture
            .is_some_and(|(source, _)| source == Source::Pen)
        {
            self.rag_gesture = None;
        }
        if self
            .stroke
            .as_ref()
            .is_some_and(|stroke| stroke.source == Source::Pen)
        {
            self.end_stroke();
        }
    }

    fn refresh_canvas(&mut self) {
        self.commands
            .push(Command::Dab(Dab::operation(Surface::Canvas.bounds(), 1)));
    }

    fn dry_canvas(&mut self) {
        self.end_stroke();
        self.snapshot_with_label(Some(DRY_CANVAS_LABEL));
        self.recording.events.push(RecordedEvent::DryCanvas);
        self.commands.push(Command::DryCanvas);
        self.dry_notice_until = Some(Instant::now() + Duration::from_secs(3));
        self.window.request_redraw();
        audio::play(audio::Sound::BrassClick);
    }

    fn toggle_tile(&mut self) {
        self.end_stroke();
        self.paint.tile = !self.paint.tile;
        self.recording.events.push(RecordedEvent::SetTile {
            enabled: self.paint.tile,
        });
        self.refresh_canvas();
        self.workbench_status = if self.paint.tile {
            "Seamless tiling enabled: strokes wrap across canvas edges.".into()
        } else {
            "Seamless tiling disabled.".into()
        };
    }

    fn toggle_reference(&mut self) {
        self.paint.layers.reference_visible = !self.paint.layers.reference_visible;
        self.refresh_canvas();
    }

    fn clear_paint_canvas(&mut self) {
        self.end_stroke();
        self.snapshot();
        self.recording.events.push(RecordedEvent::Clear {
            surface: recording::SurfaceKind::Canvas,
        });
        self.commands.push(Command::Clear(Surface::Canvas));
    }

    fn import_reference_dialog(&mut self) {
        self.end_stroke();
        if let Some(path) = rfd::FileDialog::new()
            .set_parent(&*self.window)
            .add_filter("PNG image", &["png"])
            .pick_file()
        {
            match gpu::load_png_as_reference_sized(&path, self.paint.dims) {
                Ok(words) => {
                    self.paint.layers.reference_visible = true;
                    self.recording.events.push(RecordedEvent::ImportReference {
                        words: words.clone(),
                    });
                    self.commands.push(Command::ImportReference(words));
                    self.status = format!("Loaded reference {}", path.display());
                    audio::play(audio::Sound::BrassClick);
                }
                Err(err) => {
                    self.status = format!("Reference import failed: {err}");
                }
            }
        }
    }

    fn import_underlayer_dialog(&mut self) {
        self.end_stroke();
        if self.plates.on_glass() {
            self.status = "An underlayer belongs to the board. Select the board first.".into();
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_parent(&*self.window)
            .add_filter("PNG image", &["png"])
            .pick_file()
        {
            match gpu::load_png_as_substrate_sized(&path, self.paint.dims) {
                Ok(words) => {
                    self.snapshot();
                    self.recording.events.push(RecordedEvent::ImportUnderlayer {
                        path: path.display().to_string(),
                    });
                    self.commands.push(Command::ImportUnderlayer(words));
                    self.status = format!("Imported dried underlayer {}", path.display());
                    audio::play(audio::Sound::BrassClick);
                }
                Err(err) => {
                    self.status = format!("Underlayer import failed: {err}");
                }
            }
        }
    }

    fn set_canvas_dims(&mut self, dims: gpu::CanvasDims) {
        self.reset_history();
        self.recording = Recording::default();
        self.current_project = None;
        self.workbench.session = workbench::Session::default();
        self.paint.metal_preview = gpu::MetalPreview::Off;
        self.paint.resize_canvas(dims);
        self.mark_document_clean();
        let view = self.paint.display_view();
        self.renderer.update_egui_texture_from_wgpu_texture(
            &self.device,
            &view,
            wgpu::FilterMode::Linear,
            self.texture_id,
        );
        self.view.aspect = dims.width as f32 / dims.height as f32;
        self.view.zoom = 1.0;
        self.view.pan = egui::Vec2::ZERO;
        self.commands.clear();
        self.commands.push(Command::Initialize);
        recording::equip_cabinet(&mut self.commands);
        self.recording.canvas_width = Some(dims.width);
        self.recording.canvas_height = Some(dims.height);
        self.update_canvas();
        self.status = format!("Canvas size: {} × {}", dims.width, dims.height);
    }

    fn gif_export_ui(&mut self, ctx: &egui::Context) {
        if !self.show_gif_export {
            return;
        }
        let mut open = self.show_gif_export;
        let mut save = false;
        egui::Window::new("Export Animated GIF")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                save = self.gif_preview.ui(
                    ui,
                    &mut self.gif_options,
                    &self.paint,
                    &self.device,
                    &mut self.renderer,
                );
            });
        self.show_gif_export = open;
        if save {
            self.end_stroke();
            if let Some(path) = rfd::FileDialog::new()
                .set_parent(&*self.window)
                .add_filter("Animated GIF", &["gif"])
                .set_file_name(self.export_name(".gif"))
                .save_file()
            {
                self.export_path = Some(PendingExport::Gif(path, self.gif_options));
                self.show_gif_export = false;
                self.window.request_redraw();
            }
        }
    }

    fn texture_set_ui(&mut self, ctx: &egui::Context) {
        if !self.show_texture_set {
            return;
        }
        let mut open = self.show_texture_set;
        let mut choose_folder = false;
        egui::Window::new("Export Texture Set")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Game-engine PBR maps (16-bit PNG) plus a manifest:");
                ui.horizontal_wrapped(|ui| {
                    for profile in texture_set::Profile::ALL {
                        let selected = self.texture_set_options.profile == profile;
                        if ui
                            .add(egui::SelectableLabel::new(
                                selected,
                                egui::RichText::new(profile.name()).size(15.0),
                            ))
                            .clicked()
                        {
                            self.texture_set_options.profile = profile;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Name:");
                    let name = self
                        .texture_set_options
                        .name
                        .get_or_insert_with(String::new);
                    ui.text_edit_singleline(name);
                });
                ui.checkbox(
                    &mut self.texture_set_options.alpha,
                    "Paint-only albedo with alpha (decals)",
                );
                ui.checkbox(
                    &mut self.texture_set_options.smooth_height,
                    "Smooth height tooth",
                );
                ui.add_space(6.0);
                if ui.button("Choose Folder & Export…").clicked() {
                    choose_folder = true;
                }
            });
        self.show_texture_set = open;
        if choose_folder {
            self.end_stroke();
            if let Some(dir) = rfd::FileDialog::new()
                .set_parent(&*self.window)
                .pick_folder()
            {
                self.pending_texture_set = Some((dir, self.texture_set_options.clone()));
                self.show_texture_set = false;
                self.window.request_redraw();
            }
        }
    }

    fn new_painting_ui(&mut self, ctx: &egui::Context) {
        if !self.show_new_painting {
            return;
        }
        let mut open = self.show_new_painting;
        let mut create = None;
        let mut cancel = false;
        egui::Window::new("New Painting")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Choose a size for the blank painting.");
                ui.horizontal_wrapped(|ui| {
                    for (label, w, h) in [
                        ("1024×1024 (1:1)", 1024, 1024),
                        ("1024×256 (4:1 Panorama)", 1024, 256),
                        ("2048×512 (4:1 Hi-Res)", 2048, 512),
                        ("1280×720 (HD)", 1280, 720),
                        ("2560×1440 (QHD)", 2560, 1440),
                        ("3840×2160 (4K UHD)", 3840, 2160),
                        ("1024×768 (4:3)", 1024, 768),
                        ("512×512 (Profile)", 512, 512),
                    ] {
                        if ui.button(label).clicked() {
                            self.pending_canvas_w = w;
                            self.pending_canvas_h = h;
                        }
                    }
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label("Width:");
                    ui.add(
                        egui::DragValue::new(&mut self.pending_canvas_w)
                            .range(128..=4096)
                            .speed(8),
                    );
                    ui.label("Height:");
                    ui.add(
                        egui::DragValue::new(&mut self.pending_canvas_h)
                            .range(128..=4096)
                            .speed(8),
                    );
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Create Blank Painting").clicked() {
                        create = Some(gpu::CanvasDims::new(
                            self.pending_canvas_w,
                            self.pending_canvas_h,
                        ));
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        self.show_new_painting = open && !cancel;
        if let Some(dims) = create {
            self.request_document_action(DocumentAction::New(dims));
            self.show_new_painting = false;
        }
    }

    fn apply_loaded_project(
        &mut self,
        mut meta: project::ProjectMeta,
        bytes: Arc<Vec<u8>>,
        current_project: Option<PathBuf>,
        status: String,
    ) {
        self.reset_history();
        self.paint.metal_preview = gpu::MetalPreview::Off;
        let target_dims = gpu::CanvasDims::new(meta.canvas_width, meta.canvas_height);
        if self.paint.dims != target_dims {
            self.set_canvas_dims(target_dims);
        }
        self.workbench.session.loads = meta.loads;
        let (enabled, ready) = project::auto_flow_state(&bytes);
        self.workbench.session.auto_flow = enabled;
        self.workbench.session.feed_ready = ready;
        for (dst, src) in self.workbench.session.jars.iter_mut().zip(meta.jars.iter()) {
            *dst = *src;
        }
        self.workbench.sizes = meta.sizes;
        self.workbench.angle = meta.angle;
        self.brush = meta.brush();
        self.ink_selected = meta.ink_selected;
        self.charcoal_erase = meta.charcoal_erase;
        self.charcoal_size = meta.charcoal_size;
        meta.lighting
            .apply_to(&mut self.paint, self.default_neural_gloss);
        self.workbench.lighting = self.paint.lighting;
        self.paint.layers = meta.layers.into();
        self.paint.tile = meta.tile;
        self.recording = meta.recording;
        if let Some(path) = &current_project {
            self.recent_paintings.remember(path);
        }
        self.current_project = current_project;
        self.mark_document_clean();
        self.commands.push(Command::LoadProject(bytes));
        if let Some(plates) = meta.plates.take() {
            let coats = self.plates.open(&self.device, &self.queue, plates);
            self.commands.push(Command::SetCoats(coats));
        }
        self.status = status;
        audio::play(audio::Sound::BrassClick);
    }

    fn load_mixing_matrix_demo(&mut self) {
        self.end_stroke();
        const DEMO_BYTES: &[u8] =
            include_bytes!("../demos/studio-essentials-mixing-matrix.pigment");
        match project::read_project_bytes(DEMO_BYTES) {
            Ok((meta, bytes)) => {
                self.apply_loaded_project(
                    meta,
                    bytes,
                    None,
                    "Loaded Studio Essentials Mixing Matrix demo (Save As to keep a copy)".into(),
                );
            }
            Err(err) => {
                self.status = format!("Demo load failed: {err}");
            }
        }
    }

    fn load_uhd_mixing_matrix_demo(&mut self) {
        let result = Recording::parse(UHD_MIXING_MATRIX).and_then(|recording| {
            let dims = gpu::CanvasDims::new(
                recording.canvas_width.ok_or("4K demo width is missing.")?,
                recording
                    .canvas_height
                    .ok_or("4K demo height is missing.")?,
            );
            let mut tile = recording.tile.unwrap_or(false);
            let commands =
                recording::compile_events_dims(&recording.events, &mut tile, None, dims)?;
            Ok((recording, dims, tile, commands))
        });
        match result {
            Ok((recording, dims, tile, commands)) => {
                self.set_canvas_dims(dims);
                recording::apply_recording_lighting(&mut self.paint, recording.lighting.as_ref());
                self.workbench.lighting = self.paint.lighting;
                self.paint.tile = tile;
                self.gravity.enabled = false;
                self.recording = recording;
                self.replay_queue.extend(commands);
                self.loading_uhd_demo = true;
                self.status = "Building the 4K UHD Mixing Matrix…".into();
                self.window.request_redraw();
            }
            Err(error) => self.status = format!("4K demo load failed: {error}"),
        }
    }

    fn document_appearance(&self) -> document::Appearance {
        document::Appearance::new(
            self.workbench.lighting,
            self.paint.layers,
            self.paint.canvas_tilt,
            self.paint.neural_gloss,
        )
    }

    fn document_is_dirty(&self) -> bool {
        self.document.is_dirty(self.document_appearance())
            || self.commands.iter().any(Command::changes_document)
    }

    fn mark_document_clean(&mut self) {
        self.document
            .mark_saved(self.document.stamp(self.document_appearance()));
        self.title_dirty = None;
    }

    fn refresh_document_title(&mut self) {
        let dirty = self.document_is_dirty();
        if self.title_dirty != Some(dirty) {
            let name = document::name(self.current_project.as_deref());
            let marker = if dirty { " *" } else { "" };
            self.window
                .set_title(&format!("{name}{marker} — Pigment Studio"));
            self.title_dirty = Some(dirty);
        }
    }

    fn request_document_action(&mut self, action: DocumentAction) {
        if self.document_action.is_none()
            && self.action_after_save.is_none()
            && self.confirm_document_action.is_none()
        {
            self.document_action = Some(action);
            self.window.request_redraw();
        }
    }

    fn document_action_busy(&self) -> bool {
        self.exporting.is_some()
            || self.film_is_busy()
            || self.export_path.is_some()
            || self.pending_texture_set.is_some()
            || self.pending_agent.is_some()
            || self.placement_pending
            || self.loading_uhd_demo
            || self.pending_note.is_some()
            || self.saving_note.is_some()
    }

    // Returns true when the event loop may close the window.
    fn run_document_action(&mut self) -> bool {
        let Some(action) = self.document_action.take() else {
            return false;
        };
        self.end_stroke();
        if !std::mem::take(&mut self.discard_confirmed) && self.document_is_dirty() {
            self.confirm_document_action = Some(action);
            self.window.set_minimized(false);
            self.window.request_redraw();
            return false;
        }
        match action {
            DocumentAction::New(dims) => self.set_canvas_dims(dims),
            DocumentAction::OpenDialog => self.open_project_dialog(),
            DocumentAction::Open(path) => self.open_project_path(path),
            DocumentAction::Demo => self.load_mixing_matrix_demo(),
            DocumentAction::UhdDemo => self.load_uhd_mixing_matrix_demo(),
            DocumentAction::Update => {
                self.installing_update =
                    self.updates.as_mut().and_then(updates::Updates::take_ready);
                return self.installing_update.is_some();
            }
            DocumentAction::Exit => return true,
        }
        self.window.request_redraw();
        false
    }

    fn unsaved_prompt_ui(&mut self, ctx: &egui::Context) {
        if self.confirm_document_action.is_none() {
            return;
        }
        #[derive(Clone, Copy)]
        enum Choice {
            Save,
            Discard,
            Cancel,
        }
        let name = document::name(self.current_project.as_deref());
        let modal = egui::Modal::new(egui::Id::new("unsaved_painting")).show(ctx, |ui| {
            ui.heading("Unsaved painting");
            ui.label(format!("Save changes to {name}?"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    Some(Choice::Save)
                } else if ui.button("Discard").clicked() {
                    Some(Choice::Discard)
                } else if ui.button("Cancel").clicked() {
                    Some(Choice::Cancel)
                } else {
                    None
                }
            })
            .inner
        });
        let choice = modal
            .inner
            .or_else(|| modal.should_close().then_some(Choice::Cancel));
        if let Some(choice) = choice {
            self.reset_pen();
            let action = self.confirm_document_action.take();
            match choice {
                Choice::Save => {
                    self.save_project_dialog(false);
                    if matches!(self.export_path, Some(PendingExport::Project(_))) {
                        self.action_after_save = action;
                    }
                }
                Choice::Discard => {
                    self.discard_confirmed = true;
                    self.document_action = action;
                }
                Choice::Cancel => {}
            }
            self.window.request_redraw();
        }
    }

    fn open_project_dialog(&mut self) {
        self.end_stroke();
        if let Some(p) = rfd::FileDialog::new()
            .set_parent(&*self.window)
            .add_filter("Pigment Studio project", &["pigment"])
            .pick_file()
        {
            self.open_project_path(p);
        }
    }

    fn open_project_path(&mut self, path: PathBuf) {
        self.end_stroke();
        match project::read_project(&path) {
            Ok((meta, bytes)) => {
                let status = format!("Opened {}", path.display());
                self.apply_loaded_project(meta, bytes, Some(path), status);
            }
            Err(error) => {
                self.recent_paintings.remove_missing(&path);
                self.status = format!("Open failed: {error}");
            }
        }
    }

    fn save_project_dialog(&mut self, save_as: bool) {
        self.end_stroke();
        let target = if !save_as {
            self.current_project.clone().or_else(|| {
                rfd::FileDialog::new()
                    .set_parent(&*self.window)
                    .set_file_name("painting.pigment")
                    .add_filter("Pigment Studio project", &["pigment"])
                    .save_file()
            })
        } else {
            rfd::FileDialog::new()
                .set_parent(&*self.window)
                .set_file_name("painting.pigment")
                .add_filter("Pigment Studio project", &["pigment"])
                .save_file()
        };
        if let Some(path) = target {
            self.export_path = Some(PendingExport::Project(path));
            self.window.request_redraw();
        }
    }

    fn project_meta(&self) -> project::ProjectMeta {
        project::ProjectMeta {
            calibration_version: project::CURRENT_CALIBRATION_VERSION,
            canvas_width: self.paint.dims.width,
            canvas_height: self.paint.dims.height,
            loads: self.workbench.session.loads,
            jars: self.workbench.session.jars.to_vec(),
            sizes: self.workbench.sizes,
            angle: self.workbench.angle,
            brush: self.brush.into(),
            ink_selected: self.ink_selected,
            charcoal_erase: self.charcoal_erase,
            charcoal_size: self.charcoal_size,
            lighting: recording::LightingConfig::from(self.workbench.lighting)
                .with_render_state(&self.paint),
            layers: self.paint.layers.into(),
            tile: self.paint.tile,
            recording: self.recording.clone(),
            plates: None,
        }
    }

    fn export_stem(&self) -> &str {
        self.current_project
            .as_deref()
            .and_then(std::path::Path::file_stem)
            .and_then(std::ffi::OsStr::to_str)
            .filter(|stem| !stem.is_empty())
            .unwrap_or("painting")
    }

    fn export_name(&self, suffix: &str) -> String {
        format!("{}{suffix}", self.export_stem())
    }

    fn export_png_dialog(&mut self, kind: gpu::ExportKind, suffix: &str) {
        self.end_stroke();
        if let Some(p) = rfd::FileDialog::new()
            .set_parent(&*self.window)
            .set_file_name(self.export_name(suffix))
            .add_filter("PNG image", &["png"])
            .save_file()
        {
            self.export_path = Some(PendingExport::Image(p, kind));
        }
    }

    fn export_palette_dialog(&mut self) {
        self.end_stroke();
        if let Some(p) = rfd::FileDialog::new()
            .set_parent(&*self.window)
            .set_file_name(self.export_name("-palette.json"))
            .add_filter("JSON palette", &["json"])
            .add_filter("GIMP palette", &["gpl"])
            .save_file()
        {
            self.export_path = Some(PendingExport::Palette(p));
        }
    }

    fn save_recording_dialog(&mut self) {
        self.end_stroke();
        if let Some(p) = rfd::FileDialog::new()
            .set_parent(&*self.window)
            .set_file_name(self.export_name("-strokes.json"))
            .add_filter("JSON recording", &["json"])
            .add_filter("Compressed recording (.json.gz)", &["gz"])
            .save_file()
        {
            let mut rec = self.recording.clone();
            rec.lighting = Some(
                recording::LightingConfig::from(self.workbench.lighting)
                    .with_render_state(&self.paint),
            );
            rec.tile = Some(self.paint.tile);
            match recording::save(&p, &rec) {
                Ok(()) => {
                    self.status = format!("Saved recording {}", p.display());
                }
                Err(err) => {
                    self.status = format!("Save recording failed: {err}");
                }
            }
        }
    }

    fn apply_recording_dialog(&mut self) {
        self.end_stroke();
        if let Some(p) = rfd::FileDialog::new()
            .set_parent(&*self.window)
            .add_filter("JSON recording", &["json"])
            .add_filter("Compressed recording (.json.gz)", &["gz"])
            .pick_file()
        {
            match recording::read_text(&p)
                .map_err(|e| e.to_string())
                .and_then(|s| Recording::parse(&s))
                .and_then(|rec| {
                    let mut tile = rec.tile.unwrap_or(self.paint.tile);
                    let cmds = recording::compile_events_dims(
                        &rec.events,
                        &mut tile,
                        p.parent(),
                        self.paint.dims,
                    )?;
                    self.check_plate_events(&rec.events)?;
                    Ok((rec, tile, cmds))
                }) {
                Ok((rec, tile, cmds)) => {
                    self.snapshot();
                    self.paint.tile = tile;
                    self.recording.events.extend(rec.events);
                    self.commands.extend(cmds);
                    self.status = format!("Applied recording {}", p.display());
                }
                Err(err) => {
                    self.status = format!("Could not apply recording: {err}");
                }
            }
        }
    }

    fn codex_chat_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Codex");
            if ui.button("Hide").clicked() {
                self.codex_panel = false;
            }
        });
        let idle = self.codex_run.is_none();
        ui.add_enabled_ui(idle, |ui| {
            if ui.button("Choose Codex executable…").clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_parent(&*self.window)
                    .add_filter("Executable", &["exe"])
                    .pick_file()
                {
                    self.codex_exe = Some(path);
                }
            }
            if self.codex_exe.is_none() {
                ui.label("Choose a signed-in Codex executable to begin.");
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Add reference…").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_parent(&*self.window)
                        .add_filter("Images", &["png", "jpg", "jpeg"])
                        .pick_file()
                    {
                        self.codex_reference = Some(path);
                    }
                }
                if self.codex_reference.is_some() && ui.button("Remove").clicked() {
                    self.codex_reference = None;
                }
            });
            if let Some(reference) = &self.codex_reference {
                ui.label(
                    reference
                        .file_name()
                        .unwrap_or(reference.as_os_str())
                        .to_string_lossy(),
                );
                ui.small("The reference and canvas preview are sent to Codex for review.");
            } else {
                ui.small("Canvas previews are sent to Codex for review.");
            }
            ui.add(
                egui::TextEdit::multiline(&mut self.codex_prompt)
                    .id(egui::Id::new("codex-prompt"))
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .hint_text("Describe a paint pass…"),
            );
            let ready = self.codex_exe.is_some()
                && self.agent_attachment.is_none()
                && self.can_attach_agent()
                && !self.codex_prompt.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new("Send")).clicked() {
                self.start_codex_chat();
            }
        });
        if let Some(preview) = &self.codex_preview {
            let size = preview.size_vec2();
            let scale = (ui.available_width() / size.x).min(1.0);
            ui.image((preview.id(), size * scale));
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.label(&self.codex_transcript);
            });
    }

    fn start_codex_chat(&mut self) {
        self.attach_agent();
        let Some(attachment) = &self.agent_attachment else {
            return;
        };
        let Some(codex) = &self.codex_exe else {
            return;
        };
        let prompt = self.codex_prompt.trim();
        match codex_chat::Run::start(
            codex,
            self.codex_reference.as_deref(),
            prompt,
            &attachment.session(),
        ) {
            Ok(run) => {
                self.codex_preview = None;
                self.codex_transcript = format!("You\n{prompt}\n\nCodex\n");
                self.codex_prompt.clear();
                self.codex_run = Some(run);
                self.agent_status = "Codex is preparing a paint pass.".into();
            }
            Err(error) => self.finish_agent_run(&error),
        }
    }

    fn poll_codex_chat(&mut self) {
        let Some(run) = &self.codex_run else {
            return;
        };
        let mut result = None;
        for activity in run.activity.try_iter().take(128) {
            match activity {
                codex_chat::Activity::Text(text) => {
                    if self.codex_transcript.len() < 48_000 {
                        self.codex_transcript.push_str(&text);
                    }
                }
                codex_chat::Activity::Preview(image) => {
                    self.codex_preview = Some(self.egui_state.egui_ctx().load_texture(
                        "codex-canvas-preview",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
                codex_chat::Activity::Finished(finished) => result = Some(finished),
            }
            // The transcript scrolls to its new end one frame after the text arrives.
            self.egui_state.egui_ctx().request_repaint();
            self.window.request_redraw();
        }
        if let Some(result) = result {
            self.codex_run = None;
            let status = match result {
                Ok(()) => "Codex finished.".to_owned(),
                Err(err) => err,
            };
            self.codex_transcript.push_str(&format!("\n\n{status}"));
            if self.pending_agent.is_some() {
                self.cancel_agent_after_pass = true;
            } else if self.agent_attachment.is_some() {
                self.finish_agent_run(&format!("{status} You have the brush."));
            }
        }
    }

    fn can_attach_agent(&self) -> bool {
        self.drawable
            && self.codex_run.is_none()
            && self.stroke.is_none()
            && self.commands.is_empty()
            && self.replay_queue.is_empty()
            && !self.restoring_undo
            && !self.move_tool.is_busy()
            && self.plate_request.is_none()
            && !self.placement_pending
            && self.exporting.is_none()
            && self.export_path.is_none()
            && !self.paint.ink_is_wet()
            && !self.gravity.enabled
            && !self.show_new_painting
            && !self.show_texture_set
            && !self.show_gif_export
            && !self.film.show_export
            && !self.film_is_busy()
            && self.active_note_at.is_none()
    }

    fn attach_agent(&mut self) {
        let ids = std::iter::once(&self.recording)
            .chain(self.plates.parked_recordings())
            .flat_map(|recording| &recording.events)
            .filter_map(|event| match event {
                RecordedEvent::Stroke { id, .. } => id.clone(),
                _ => None,
            })
            .collect();
        match live_agent::Attachment::start(self.paint.dims, self.paint.tile, ids) {
            Ok(attachment) => {
                self.reset_pen();
                self.agent_attachment = Some(attachment);
                self.agent_status = "Agent has the brush. Copy the live command to connect.".into();
            }
            Err(error) => self.agent_status = format!("Could not attach agent: {error}"),
        }
        self.window.request_redraw();
    }

    fn agent_controls(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if self.codex_run.is_none() && ui.button("Copy live command").clicked() {
                if let Some(attachment) = &self.agent_attachment {
                    let command = attachment.command();
                    #[cfg(windows)]
                    match clipboard_win::set_clipboard_string(&command) {
                        Ok(()) => self.agent_status = "Live command copied.".into(),
                        Err(error) => {
                            self.agent_status = format!("Could not copy live command: {error}")
                        }
                    }
                    #[cfg(not(windows))]
                    ui.ctx().copy_text(command);
                }
            }
            if let Some(attachment) = &self.agent_attachment {
                let paused = attachment.is_paused();
                if ui
                    .add_enabled(
                        !self.cancel_agent_after_pass,
                        egui::Button::new(if paused { "Resume" } else { "Pause" }),
                    )
                    .clicked()
                {
                    attachment.set_paused(!paused);
                }
            }
            if ui
                .add_enabled(
                    !self.cancel_agent_after_pass,
                    egui::Button::new("Cancel run"),
                )
                .on_hover_text("Keep completed passes and return the brush after any active pass")
                .clicked()
            {
                if let Some(run) = &mut self.codex_run {
                    run.cancel();
                }
                if self.pending_agent.is_some() {
                    if let Some(attachment) = &self.agent_attachment {
                        attachment.set_paused(true);
                    }
                    self.cancel_agent_after_pass = true;
                } else {
                    self.finish_agent_run("Agent run canceled. You have the brush.");
                }
            }
            if ui
                .add_enabled(
                    self.pending_agent.is_none(),
                    egui::Button::new("Disconnect agent"),
                )
                .clicked()
            {
                self.finish_agent_run("You have the brush.");
            }
        });
        ui.label(&self.agent_status);
        if self.codex_run.is_none() {
            ui.weak(
                "Turn on Move stroke and click a stroke to show your agent which one you mean.",
            );
        }
        if self.cancel_agent_after_pass {
            ui.label("Canceling after the current pass.");
        } else if self
            .agent_attachment
            .as_ref()
            .is_some_and(live_agent::Attachment::is_paused)
        {
            ui.label("Paused. The current pass can finish.");
        }
    }

    fn finish_agent_run(&mut self, status: &str) {
        if let Some(run) = &mut self.codex_run {
            run.cancel();
        }
        self.agent_attachment = None;
        self.move_tool.release_agent();
        self.cancel_agent_after_pass = false;
        self.reset_pen();
        self.agent_status = status.into();
        self.window.request_redraw();
    }

    fn poll_agent_attachment(&mut self) {
        if let Some((readback, _)) = &self.agent_capture {
            let _ = self.device.poll(wgpu::Maintain::Poll);
            let result = match readback.try_recv() {
                Ok(result) => result,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Err("Capture readback stopped.".into())
                }
            };
            if let Some((_, complete)) = self.agent_capture.take() {
                let _ = complete.send(result);
            }
        }
        if self.agent_attachment.is_none() {
            return;
        }
        if let Some(readback) = &self.agent_readback {
            let _ = self.device.poll(wgpu::Maintain::Poll);
            let result = match readback.try_recv() {
                Ok(result) => result,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("Readback stopped.".into()),
            };
            self.agent_readback = None;
            if let Some((name, complete)) = self.pending_agent.take() {
                self.agent_status = format!("Agent completed: {name}");
                match result {
                    Ok(bytes) => {
                        let (enabled, ready) = project::auto_flow_state(&bytes);
                        self.workbench.session.auto_flow = enabled;
                        self.workbench.session.feed_ready = ready;
                        for brush in Brush::ALL {
                            let lanes = brush.load_lanes();
                            let mass: f32 = bytes[lanes.start as usize * gpu::PIGMENT_BYTES
                                ..lanes.end as usize * gpu::PIGMENT_BYTES]
                                .chunks_exact(gpu::PIGMENT_BYTES)
                                .flat_map(|paint| paint[..32].chunks_exact(4))
                                .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()))
                                .sum();
                            self.workbench.session.loads[brush.index()] =
                                (mass / 184_000.0).clamp(0., 1.);
                        }
                    }
                    Err(_) => self.agent_status.push_str(" (brush meter unavailable)"),
                }
                let _ = complete.send(Ok(()));
                if self.cancel_agent_after_pass {
                    self.agent_attachment = None;
                    self.cancel_agent_after_pass = false;
                    self.reset_pen();
                    self.agent_status
                        .push_str(". Run canceled. You have the brush.");
                }
                self.window.request_redraw();
            }
            return;
        }
        if self.pending_agent.is_some()
            || !self.commands.is_empty()
            || !self.replay_queue.is_empty()
            || self.restoring_undo
            || self.move_tool.is_busy()
            || self.plate_request.is_some()
            || self.film_is_busy()
            || self.document_action.is_some()
            || self.confirm_document_action.is_some()
            || self.action_after_save.is_some()
        {
            return;
        }
        if let Some(capture) = self
            .agent_attachment
            .as_ref()
            .and_then(|a| a.captures.try_recv().ok())
        {
            let [x, y, width, height] = capture.bounds;
            let look = (self.plates).check_look(capture.onion, capture.camera);
            let frame = capture.frame.map(|frame| self.plates.check_frame(frame));
            let frame = match look.and_then(|()| frame.transpose()) {
                Ok(frame) => frame,
                Err(message) => {
                    let _ = capture.complete.send(Err(message));
                    return;
                }
            };
            let looking_at = self.plates.peek(frame);
            let through = self.plates.look_through(capture.camera);
            let buffer = if capture.onion {
                (self.plates).capture_onion(
                    &self.device,
                    &self.queue,
                    &mut self.paint,
                    capture.bounds,
                )
            } else {
                let mut encoder = self.device.create_command_encoder(&Default::default());
                let dims = gpu::CanvasDims { width, height };
                let buffer = (self.plates)
                    .show_now(&self.device, &self.queue, &mut self.paint)
                    .readback_region(&self.device, &mut encoder, x, y, dims);
                self.queue.submit([encoder.finish()]);
                Ok(buffer)
            };
            self.plates.peek(looking_at);
            self.plates.look_through(through);
            self.window.request_redraw();
            match buffer {
                Ok(buffer) => {
                    let bytes = PaintGpu::map_bytes_async(buffer);
                    self.agent_capture = Some((bytes, capture.complete));
                }
                Err(message) => drop(capture.complete.send(Err(message))),
            }
            return;
        }
        if !self.drawable {
            return;
        }
        let job = self.agent_attachment.as_ref();
        if let Some(job) = job.and_then(|agent| agent.strokes.try_recv().ok()) {
            self.run_stroke_job(job);
            return;
        }
        let job = self.agent_attachment.as_ref();
        if let Some(job) = job.and_then(|agent| agent.films.try_recv().ok()) {
            self.run_film_job(job);
            return;
        }
        let job = self.agent_attachment.as_ref();
        if let Some(job) = job.and_then(|agent| agent.plates.try_recv().ok()) {
            self.run_plate_job(job);
            return;
        }
        let Some(batch) = self
            .agent_attachment
            .as_ref()
            .and_then(|a| a.batches.try_recv().ok())
        else {
            return;
        };
        if self
            .agent_attachment
            .as_ref()
            .is_some_and(live_agent::Attachment::is_paused)
        {
            let _ = batch.complete.send(Err(
                "Studio has paused agent painting. Retry after Resume.".into(),
            ));
            return;
        }
        if let Err(message) = self.check_plate_events(&batch.events) {
            let _ = batch.complete.send(Err(message));
            return;
        }
        self.snapshot();
        for event in &batch.events {
            match event {
                RecordedEvent::SaveSwatch { slot, .. } => self.workbench.session.jars[*slot] = true,
                RecordedEvent::RemoveSwatch { slot } => self.workbench.session.jars[*slot] = false,
                _ => {}
            }
        }
        self.commands.extend(batch.commands);
        self.recording.events.extend(batch.events);
        self.agent_status = format!("Agent painting: {}", batch.name);
        self.pending_agent = Some((batch.name, batch.complete));
        self.window.request_redraw();
    }

    fn layout(&mut self, ctx: &egui::Context) {
        let mut menu_open = false;
        let showing_unsaved_prompt = self.confirm_document_action.is_some();
        if showing_unsaved_prompt {
            self.unsaved_prompt_ui(ctx);
        }
        let mut showing_dialog = showing_unsaved_prompt;
        if !showing_unsaved_prompt && self.inspection.show(ctx) {
            self.inspection.snapshot(
                &self.device,
                &self.queue,
                self.plates
                    .show_now(&self.device, &self.queue, &mut self.paint),
            );
            ctx.request_repaint();
        }
        if let Some(updates) = self.updates.as_mut().filter(|_| !showing_unsaved_prompt) {
            showing_dialog |= updates.dialog_is_open();
            // Like an open menu, the dialog keeps the pen off the canvas.
            menu_open |= updates.dialog_is_open();
            if updates.dialog(ctx) {
                self.request_document_action(DocumentAction::Update);
            }
        }
        if let Some(dialog) = self.skill_dialog.as_mut().filter(|_| !showing_dialog) {
            showing_dialog = true;
            menu_open = true;
            if dialog.show(ctx) {
                self.skill_dialog = None;
            }
        }
        if self.restoring_undo {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.centered_and_justified(|ui| ui.label("Restoring painting…"));
            });
            return;
        }
        if !showing_dialog
            && !ctx.wants_keyboard_input()
            && ctx.input_mut(|input| {
                let mut toggle = false;
                input.events.retain(|event| {
                    if let egui::Event::Key {
                        key: egui::Key::Space,
                        pressed: true,
                        repeat,
                        modifiers,
                        ..
                    } = event
                    {
                        if *modifiers == egui::Modifiers::NONE {
                            toggle |= !repeat;
                            return false;
                        }
                    }
                    true
                });
                toggle
            })
        {
            self.workbench_visible = !self.workbench_visible;
        }
        let prev_lighting = self.workbench.lighting;
        let prev_neural_gloss = self.paint.neural_gloss;
        let prev_reflection_only = self.paint.reflection_only;
        let prev_metal = self.paint.metal_preview;
        let prev_mica_thickness = self.paint.mica_thickness_nm;
        let prev_canvas_tilt = self.paint.canvas_tilt;
        egui::TopBottomPanel::top("tools").frame(egui::Frame::new().fill(studio_style::PANEL).stroke(egui::Stroke::new(1., studio_style::TRIM)).inner_margin(egui::Margin::symmetric(10, 5))).show(ctx, |ui| {
            if self.agent_attachment.is_some() {
                self.agent_controls(ui);
                return;
            }
            let typing = showing_dialog || ctx.wants_keyboard_input();
            if !typing && self.workbench.sampling && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.workbench.sampling=false;
                if self.jar_sample.take().is_some() {
                    self.placement_result=None;
                    self.placement_pending=false;
                }
                self.workbench_status.clear();
            }
            let can_undo = !self.placement_pending && !self.restoring_undo && self.replay_queue.is_empty()
                && (self.gpu_undo_depth > 0
                    || self.slide_tool.can_undo()
                    || self.can_undo_camera());
            let can_export = self.exporting.is_none() && !self.film_is_busy() && self.export_path.is_none() && self.pending_texture_set.is_none() && !self.loading_uhd_demo;

            let undo_shortcut = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Z));
            let dry_shortcut = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::D));
            let tile_shortcut = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::T));
            let ref_shortcut = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::R));
            let open_shortcut = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::O));
            let save_as_shortcut = !typing
                && ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::S)
                });
            let save_shortcut = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S));
            let note_shortcut = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::N));
            let fit_shortcut = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Num0));
            let zoom_in_shortcut = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Equals));
            let zoom_out_shortcut = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Minus));
            let shrink_brush = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::OpenBracket));
            let grow_brush = !typing
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::CloseBracket));
            let f12_pressed =
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F12));

            if can_undo && undo_shortcut {
                self.perform_undo();
            }
            if dry_shortcut {
                self.dry_canvas();
            }
            if tile_shortcut {
                self.toggle_tile();
            }
            if self.paint.layers.has_reference && ref_shortcut {
                self.toggle_reference();
            }
            if can_export && open_shortcut {
                self.request_document_action(DocumentAction::OpenDialog);
            }
            if can_export && save_as_shortcut {
                self.save_project_dialog(true);
            } else if can_export && save_shortcut {
                self.save_project_dialog(false);
            }
            if note_shortcut && self.active_note_at.is_none() {
                self.note_tool = !self.note_tool;
                self.workbench_status = if self.note_tool {
                    "📌 Note tool active: Click on canvas to pin a note for the agent (N to toggle).".into()
                } else {
                    "Note tool deactivated.".into()
                };
            }
            if fit_shortcut {
                self.end_stroke();
                self.view = CanvasView::default();
                self.update_canvas();
            }
            if zoom_in_shortcut {
                if let Some(vp) = self.viewport {
                    self.view.zoom_at(vp, vp.center(), 1.25);
                    self.update_canvas();
                }
            }
            if zoom_out_shortcut {
                if let Some(vp) = self.viewport {
                    self.view.zoom_at(vp, vp.center(), 0.8);
                    self.update_canvas();
                }
            }
            if shrink_brush || grow_brush {
                let dir = if grow_brush { 1.0 } else { -1.0 };
                let step_size = |val: &mut f32, min_v: f32, max_v: f32| {
                    let delta = (*val * 0.15).clamp(2.0, 24.0).round();
                    *val = (*val + dir * delta).clamp(min_v, max_v).round();
                };
                if self.paint.layers.active == gpu::ActiveLayer::Sketch {
                    step_size(&mut self.charcoal_size, 2.0, 48.0);
                } else if self.splatter_selected {
                    step_size(&mut self.splatter.droplet_size, 4.0, 128.0);
                } else if !self.ink_selected {
                    let idx = self.brush.size_index();
                    step_size(&mut self.workbench.sizes[idx], 4.0, 300.0);
                }
            }
            if f12_pressed {
                match self.pen.save_trace() {
                    Ok(path) => self.status = format!("Input trace saved to {}", path.display()),
                    Err(error) => self.status = format!("Input trace save failed: {error}"),
                }
                if let Some(cursor_pos) = self.cursor {
                    if let Some(pt) = self.point_on(Surface::Canvas, cursor_pos) {
                        self.queue_note(pt, "Quick F12 diagnostic dump".into());
                    }
                }
            }

            egui::menu::bar(ui, |ui| {
                workbench_art::wordmark(ui);
                ui.separator();
                ui.menu_button("File", |ui| {
                    menu_open = true;
                    if ui.add_enabled(can_export, egui::Button::new("New Painting…")).clicked() {
                        self.pending_canvas_w = self.paint.dims.width;
                        self.pending_canvas_h = self.paint.dims.height;
                        self.show_new_painting = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .add_enabled(can_export, egui::Button::new("Open Project…\tCtrl+O"))
                        .clicked()
                    {
                        self.request_document_action(DocumentAction::OpenDialog);
                        ui.close_menu();
                    }
                    ui.add_enabled_ui(can_export, |ui| {
                        ui.menu_button("Open Recent", |ui| {
                            let recent = self.recent_paintings.paths().to_vec();
                            if recent.is_empty() {
                                ui.label("No recent paintings");
                            } else {
                                for path in recent {
                                    let label = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                                    if ui.button(label).on_hover_text(path.display().to_string()).clicked() {
                                        self.request_document_action(DocumentAction::Open(path));
                                        ui.close_menu();
                                        return;
                                    }
                                }
                                ui.separator();
                                if ui.button("Clear Recent List").clicked() {
                                    self.recent_paintings.clear();
                                    ui.close_menu();
                                }
                            }
                        });
                    });
                    ui.menu_button("Open Demo", |ui| {
                        if ui
                            .add_enabled(
                                can_export,
                                egui::Button::new("Studio Essentials Mixing Matrix (1024×1024)"),
                            )
                            .clicked()
                        {
                            self.request_document_action(DocumentAction::Demo);
                            ui.close_menu();
                        }
                        if ui
                            .add_enabled(
                                can_export,
                                egui::Button::new("4K UHD Mixing Matrix (3840×2160)"),
                            )
                            .clicked()
                        {
                            self.request_document_action(DocumentAction::UhdDemo);
                            ui.close_menu();
                        }
                    });
                    if ui
                        .add_enabled(can_export, egui::Button::new("Save Project\tCtrl+S"))
                        .clicked()
                    {
                        self.save_project_dialog(false);
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            can_export,
                            egui::Button::new("Save Project As…\tCtrl+Shift+S"),
                        )
                        .clicked()
                    {
                        self.save_project_dialog(true);
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Import Reference Image…").clicked() {
                        self.import_reference_dialog();
                        ui.close_menu();
                    }
                    if ui.button("Import Dried Underlayer…").clicked() {
                        self.import_underlayer_dialog();
                        ui.close_menu();
                    }
                    ui.separator();
                    ui.add_enabled_ui(can_export, |ui| {
                        ui.menu_button("Share Painting", |ui| {
                            if ui.button("Interactive Painting (HTML)…").clicked() {
                                self.end_stroke();
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_parent(&*self.window)
                                    .set_file_name(self.export_name(".html"))
                                    .add_filter("Interactive painting", &["html"])
                                    .save_file()
                                {
                                    self.export_path = Some(PendingExport::Html(path));
                                }
                                ui.close_menu();
                            }
                            if ui.button("Animated GIF…").clicked() {
                                self.gif_options.reflection_only = self.paint.reflection_only;
                                self.gif_preview.restart(self.gif_options.delay_cs);
                                self.show_gif_export = true;
                                ui.close_menu();
                            }
                            if ui
                                .add_enabled(self.plates.frames() > 1, egui::Button::new("Film…"))
                                .on_hover_text("Save all frames as a GIF, a video or numbered images")
                                .on_disabled_hover_text("Add a frame to a glass plate first")
                                .clicked()
                            {
                                self.film.show_export = true;
                                ui.close_menu();
                            }
                            if ui.button("PNG (Canvas)…").clicked() {
                                self.export_png_dialog(gpu::ExportKind::Color, ".png");
                                ui.close_menu();
                            }
                            if ui
                                .button("Transparent PNG (Paint Only)…")
                                .on_hover_text("PNG alpha is fitted over white. Colored glazes may look different over other backgrounds.")
                                .clicked()
                            {
                                self.export_png_dialog(
                                    gpu::ExportKind::Transparent,
                                    "-transparent.png",
                                );
                                ui.close_menu();
                            }
                        });
                        ui.menu_button("Export Assets", |ui| {
                            if ui.button("Height Map (PNG)…").clicked() {
                                self.export_png_dialog(
                                    gpu::ExportKind::Height,
                                    "-height.png",
                                );
                                ui.close_menu();
                            }
                            if ui.button("Normal Map (PNG)…").clicked() {
                                self.export_png_dialog(
                                    gpu::ExportKind::Normal,
                                    "-normal.png",
                                );
                                ui.close_menu();
                            }
                            if ui
                                .button("Texture Set for Game Engine…")
                                .on_hover_text("Albedo, normal, height, specular and packed roughness maps for Unreal, Unity, Godot, Blender or three.js.")
                                .clicked()
                            {
                                let stem: String = self.export_stem().chars().map(|c| {
                                    if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '_' }
                                }).collect();
                                self.texture_set_options.name = Some(stem);
                                self.show_texture_set = true;
                                ui.close_menu();
                            }
                            ui.separator();
                            let has_jars = self.workbench.session.jars.iter().any(|&o| o);
                            if ui
                                .add_enabled(has_jars, egui::Button::new("Palette (JSON / GPL)…"))
                                .on_disabled_hover_text("Fill at least one custom jar first.")
                                .clicked()
                            {
                                self.export_palette_dialog();
                                ui.close_menu();
                            }
                        });
                    });
                    ui.menu_button("Recording", |ui| {
                        if ui
                            .add_enabled(
                                !self.recording.events.is_empty(),
                                egui::Button::new("Save Stroke Recording (JSON)…"),
                            )
                            .clicked()
                        {
                            self.save_recording_dialog();
                            ui.close_menu();
                        }
                        if ui.add_enabled(can_export, egui::Button::new("Apply Recording to Current Painting…")).clicked() {
                            self.apply_recording_dialog();
                            ui.close_menu();
                        }
                    });
                    ui.separator();
                    if ui.button("Exit").clicked() {
                        self.request_document_action(DocumentAction::Exit);
                        ui.close_menu();
                    }
                });

                ui.menu_button("Edit", |ui| {
                    menu_open = true;
                    let undo_label = format!("{}\tCtrl+Z", self.undo_label());
                    if ui
                        .add_enabled(can_undo, egui::Button::new(undo_label))
                        .clicked()
                    {
                        self.perform_undo();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.add_enabled(!self.placement_pending, egui::Button::new("Clear Paint Canvas")).clicked() {
                        self.clear_paint_canvas();
                        ui.close_menu();
                    }
                    if ui.add_enabled(!self.placement_pending, egui::Button::new("Clear Mixing Palette")).clicked() {
                        self.end_stroke();
                        self.snapshot();
                        self.recording.events.push(RecordedEvent::Clear {
                            surface: recording::SurfaceKind::Palette,
                        });
                        self.commands.push(Command::Clear(Surface::Palette));
                        ui.close_menu();
                    }
                    let clear_sketch = egui::Button::new("Clear Sketch Layer");
                    if ui.add_enabled(!self.plates.on_glass(), clear_sketch).clicked() {
                        self.end_stroke();
                        self.snapshot();
                        self.recording.events.push(RecordedEvent::ClearSketch);
                        self.commands.push(Command::ClearSketch);
                        ui.close_menu();
                    }
                    if ui
                        .add_enabled(
                            self.paint.layers.has_reference,
                            egui::Button::new("Clear Reference Layer"),
                        )
                        .clicked()
                    {
                        self.recording.events.push(RecordedEvent::ClearReference);
                        self.commands.push(Command::ClearReference);
                        ui.close_menu();
                    }
                });

                ui.menu_button("Canvas", |ui| {
                    menu_open = true;
                    if ui.button("Dry Canvas\tCtrl+D").clicked() {
                        self.dry_canvas();
                        ui.close_menu();
                    }
                    let mut tiled = self.paint.tile;
                    if ui.checkbox(&mut tiled, "Seamless Tiling\tT").clicked() {
                        self.toggle_tile();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .checkbox(
                            &mut self.workbench.lighting.enabled,
                            "3D Impasto & Studio Light",
                        )
                        .changed()
                    {
                        self.paint.lighting = self.workbench.lighting;
                        self.refresh_canvas();
                    }
                    if ui.button("Reset to North Light").clicked() {
                        self.workbench.lighting.light_angle_deg = 315.0;
                        self.workbench.lighting.light_elevation_deg = 45.0;
                        self.workbench.lighting.impasto_depth = 1.0;
                        self.workbench.lighting.canvas_weave = 0.35;
                        self.workbench.lighting.specular_sheen = 1.0;
                        self.paint.lighting = self.workbench.lighting;
                        self.refresh_canvas();
                        ui.close_menu();
                    }
                });

                ui.menu_button("Layer", |ui| {
                    menu_open = true;
                    if ui
                        .radio(
                            self.paint.layers.active == gpu::ActiveLayer::Paint,
                            "Active: Paint (Oil & Ink)",
                        )
                        .clicked()
                    {
                        self.end_stroke();
                        self.paint.layers.active = gpu::ActiveLayer::Paint;
                        ui.close_menu();
                    }
                    if ui
                        .radio(
                            self.paint.layers.active == gpu::ActiveLayer::Sketch,
                            "Active: Sketch (Charcoal)",
                        )
                        .clicked()
                    {
                        self.end_stroke();
                        self.paint.layers.active = gpu::ActiveLayer::Sketch;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .checkbox(&mut self.paint.layers.paint_visible, "Show Paint Layer")
                        .changed()
                    {
                        self.refresh_canvas();
                    }
                    if ui
                        .checkbox(&mut self.paint.layers.sketch_visible, "Show Sketch Layer")
                        .changed()
                    {
                        self.refresh_canvas();
                    }
                    if ui
                        .add_enabled(
                            self.paint.layers.has_reference,
                            egui::Checkbox::new(
                                &mut self.paint.layers.reference_visible,
                                "Show Reference Layer\tR",
                            ),
                        )
                        .changed()
                    {
                        self.refresh_canvas();
                    }
                });

                ui.menu_button("Tools", |ui| {
                    menu_open = true;
                    let on_paint = self.paint.layers.active == gpu::ActiveLayer::Paint;
                    for (b, label) in [
                        (Brush::Round, "Round Brush"),
                        (Brush::Flat, "Flat Brush (Hog-Bristle)"),
                        (Brush::Filbert, "Filbert Brush"),
                        (Brush::Fan, "Fan Brush"),
                        (Brush::PaletteKnife, "Palette Knife"),
                        (Brush::SoftMop, "Soft Mop (Blender)"),
                    ] {
                        if ui
                            .radio(
                                on_paint && !self.ink_selected && !self.splatter_selected && self.brush == b,
                                label,
                            )
                            .clicked()
                        {
                            self.end_stroke();
                            self.paint.layers.active = gpu::ActiveLayer::Paint;
                            self.ink_selected = false;
                            self.splatter_selected = false;
                            self.brush = b;
                            self.leave_plate_tools();
                            ui.close_menu();
                        }
                    }
                    if ui
                        .radio(on_paint && self.splatter_selected, "Splatter / Sling (Pollock)")
                        .clicked()
                    {
                        self.end_stroke();
                        self.paint.layers.active = gpu::ActiveLayer::Paint;
                        self.ink_selected = false;
                        self.splatter_selected = true;
                        ui.close_menu();
                    }
                    if ui.radio(on_paint && self.ink_selected, "Ink Pen").clicked() {
                        self.end_stroke();
                        self.paint.layers.active = gpu::ActiveLayer::Paint;
                        self.splatter_selected = false;
                        self.ink_selected = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    let on_sketch = self.paint.layers.active == gpu::ActiveLayer::Sketch;
                    if ui
                        .radio(on_sketch && !self.charcoal_erase, "Charcoal Pencil")
                        .clicked()
                    {
                        self.end_stroke();
                        self.paint.layers.active = gpu::ActiveLayer::Sketch;
                        self.paint.layers.sketch_visible = true;
                        self.charcoal_erase = false;
                        ui.close_menu();
                    }
                    if ui
                        .radio(on_sketch && self.charcoal_erase, "Charcoal Eraser")
                        .clicked()
                    {
                        self.end_stroke();
                        self.paint.layers.active = gpu::ActiveLayer::Sketch;
                        self.paint.layers.sketch_visible = true;
                        self.charcoal_erase = true;
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("Fill Jar (Sample Color)").clicked() {
                        self.end_stroke();
                        self.paint.layers.active = gpu::ActiveLayer::Paint;
                        self.ink_selected = false;
                        self.workbench.sampling = true;
                        self.workbench_status =
                            "Tap a color on the canvas or palette to fill a custom jar.".into();
                        ui.close_menu();
                    }
                    if ui.button("Clean Brush").clicked() {
                        self.clean_brush();
                        ui.close_menu();
                    }
                    if ui.checkbox(&mut self.note_tool, "Pin Note Tool\tN").clicked() {
                        ui.close_menu();
                    }
                    let mut moving = self.move_tool.on;
                    if ui.checkbox(&mut moving, "Move Strokes").clicked() {
                        self.set_move_tool(moving);
                        ui.close_menu();
                    }
                });

                ui.menu_button("View", |ui| {
                    menu_open = true;
                    if ui.button("Fit Canvas\tCtrl+0").clicked() {
                        self.end_stroke();
                        self.view = CanvasView::default();
                        self.update_canvas();
                        ui.close_menu();
                    }
                    if ui.checkbox(&mut self.show_fps_hud, "Show FPS / Perf HUD").clicked() {
                        ui.close_menu();
                    }
                    if ui.button("Zoom In\tCtrl+=").clicked() {
                        if let Some(vp) = self.viewport {
                            self.view.zoom_at(vp, vp.center(), 1.25);
                            self.update_canvas();
                        }
                        ui.close_menu();
                    }
                    if ui.button("Zoom Out\tCtrl+-").clicked() {
                        if let Some(vp) = self.viewport {
                            self.view.zoom_at(vp, vp.center(), 0.8);
                            self.update_canvas();
                        }
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui
                        .checkbox(&mut self.inspection.open, "Studio Inspection")
                        .clicked()
                    {
                        ui.close_menu();
                    }
                    if ui
                        .checkbox(&mut self.notes_manager_open, "Notes Manager")
                        .clicked()
                    {
                        ui.close_menu();
                    }
                });

                ui.menu_button("Help", |ui| {
                    menu_open = true;
                    if ui.button("Keyboard Shortcuts…").clicked() {
                        self.show_shortcuts = true;
                        ui.close_menu();
                    }
                    if ui.button("Add /pigment to Claude Code…").clicked() {
                        self.end_stroke();
                        self.skill_dialog =
                            Some(agent_skill::SkillDialog::new(self.window.clone()));
                        ui.close_menu();
                    }
                    if ui.button("About Pigment Studio").clicked() {
                        self.show_about = true;
                        ui.close_menu();
                    }
                });
            });

            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        can_undo,
                        egui::Button::new(self.undo_label()),
                    )
                    .on_hover_text("Undo an available GPU snapshot (Ctrl+Z)")
                    .clicked()
                {
                    self.perform_undo();
                }
                if ui
                    .button("Dry")
                    .on_hover_text("Set the wet paint as a dry underlayer (Ctrl+D)")
                    .clicked()
                {
                    self.dry_canvas();
                }
                if ui
                    .selectable_label(self.paint.tile, "🔁 Tile")
                    .on_hover_text("Seamless Tiling (T)")
                    .clicked()
                {
                    self.toggle_tile();
                }
                if ui
                    .add_enabled(
                        self.paint.layers.has_reference,
                        egui::SelectableLabel::new(
                            self.paint.layers.has_reference && self.paint.layers.reference_visible,
                            "👁 Ref",
                        ),
                    )
                    .on_hover_text("Toggle Reference Layer visibility (R)")
                    .clicked()
                {
                    self.toggle_reference();
                }
                if ui
                    .selectable_label(self.note_tool, "📌 Note")
                    .on_hover_text("Pin Note tool (N). Hover and press F12 for quick dump.")
                    .clicked()
                {
                    self.note_tool = !self.note_tool;
                }
                let total_notes = self.notes.len();
                let open_notes = self.notes.iter().filter(|n| !n.done).count();
                if ui
                    .selectable_label(
                        self.notes_manager_open,
                        format!("📋 Notes ({open_notes}/{total_notes})"),
                    )
                    .clicked()
                {
                    self.notes_manager_open = !self.notes_manager_open;
                }
                if ui
                    .button("Fit")
                    .on_hover_text("Fit canvas to viewport (Ctrl+0)")
                    .clicked()
                {
                    self.end_stroke();
                    self.view = CanvasView::default();
                    self.update_canvas();
                }
                ui.selectable_label(self.show_fps_hud, "⚡ FPS")
                    .on_hover_text("Toggle live FPS, frame time, and resolution HUD")
                    .clicked()
                    .then(|| self.show_fps_hud = !self.show_fps_hud);
                if ui.add_enabled(self.can_attach_agent(), egui::Button::new("Attach agent"))
                    .on_hover_text("Give an outside agent the brush on this canvas")
                    .clicked()
                {
                    self.attach_agent();
                }
                if ui.selectable_label(self.codex_panel, "Codex").clicked() {
                    self.codex_panel = !self.codex_panel;
                    if self.codex_panel && self.codex_exe.is_none() {
                        self.codex_exe = codex_chat::find_codex();
                    }
                }
                if let Some(updates) = &mut self.updates {
                    updates.toolbar_button(ui);
                }
            });
            if !self.agent_status.is_empty() {
                ui.label(&self.agent_status);
            }
            if self.status.starts_with("Input trace") {
                ui.label(&self.status);
            }
            ui.add_space(2.);
        });

        if self.show_shortcuts {
            egui::Window::new("Keyboard Shortcuts")
                .collapsible(false)
                .resizable(false)
                .open(&mut self.show_shortcuts)
                .show(ctx, |ui| {
                    egui::Grid::new("shortcuts_grid")
                        .num_columns(2)
                        .spacing([20.0, 6.0])
                        .show(ui, |ui| {
                            for (key, desc) in [
                                ("Ctrl+Z", "Undo (available snapshots)"),
                                ("Ctrl+O", "Open .pigment project"),
                                ("Ctrl+S / Ctrl+Shift+S", "Save / Save As .pigment project"),
                                ("Ctrl+D", "Dry wet paint onto substrate"),
                                ("T", "Toggle Seamless Tiling mode"),
                                ("R", "Toggle Reference Layer visibility"),
                                ("N", "Toggle Pin Note tool"),
                                ("F12", "Quick diagnostic dump at cursor"),
                                ("Ctrl+0 / Ctrl+= / Ctrl+-", "Fit / Zoom In / Zoom Out"),
                                ("[ / ]", "Decrease / Increase brush size"),
                                ("Shift + pen hover / Shift + drag", "Pan canvas"),
                                ("Right-drag / Scroll", "Pan / Zoom canvas"),
                                ("Space", "Show or hide the right workbench dock"),
                            ] {
                                ui.strong(key);
                                ui.label(desc);
                                ui.end_row();
                            }
                        });
                });
        }

        if self.show_about {
            egui::Window::new("About Pigment Studio")
                .collapsible(false)
                .resizable(false)
                .open(&mut self.show_about)
                .show(ctx, |ui| {
                    ui.strong(concat!("Pigment Studio ", env!("CARGO_PKG_VERSION")));
                    ui.label("Authentic spectral Kubelka-Munk oil painting, charcoal sketching, and fluid ink workbench on Direct3D 12.");
                    ui.add_space(4.0);
                    ui.label("License: GPL-3.0-only");
                    ui.hyperlink("https://github.com/becool3000/PigmentStudio");
                });
        }

        self.palette = None;
        self.palette_clip = None;
        self.rag = None;
        self.overlay = None;
        if self.codex_panel {
            egui::SidePanel::right("codex_chat")
                .resizable(true)
                .default_width(250.)
                .width_range(205.0..=340.0)
                .show(ctx, |ui| self.codex_chat_ui(ui));
        }
        if self.workbench_visible {
            let dock_width = workbench_width(ctx.available_rect().width());
            egui::SidePanel::right("workbench")
                .resizable(false)
                .exact_width(dock_width)
                .show(ctx, |ui| {
                    if self.agent_attachment.is_some() {
                        ui.disable();
                    }
                    self.workbench_ui(ui);
                });
        }

        self.frames_ui(ctx);

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(studio_style::INK).inner_margin(8))
            .show(ctx, |ui| {
                let mut room = ui.available_rect_before_wrap();
                let rail = Rect::from_min_max(
                    egui::pos2(room.right() - 96.0, room.top()),
                    room.right_bottom(),
                );
                room.max.x = rail.left() - 8.0;
                ui.scope_builder(egui::UiBuilder::new().max_rect(rail), |ui| {
                    ui.add_enabled_ui(self.stroke.is_none(), |ui| {
                        canvas_tilt_control(ui, &mut self.paint.canvas_tilt);
                        ui.add_space(8.0);
                        light_pad(ui, &mut self.workbench.lighting);
                        ui.add_space(8.0);
                        self.move_tool_buttons(ui);
                    });
                });
                let viewport = physical_rect(ctx, room);
                self.viewport = Some(viewport);
                let physical = self.view.rect(viewport);
                self.canvas = Some(physical);
                self.canvas_projection = CanvasProjection::tilted(physical, self.paint.canvas_tilt);
                let scale = ctx.pixels_per_point();
                let canvas = Rect::from_min_max(
                    (physical.min.to_vec2() / scale).to_pos2(),
                    (physical.max.to_vec2() / scale).to_pos2(),
                );
                let uv = gpu::atlas_uv_dims(self.paint.dims.canvas_bounds(), self.paint.dims);
                let projection = CanvasProjection::tilted(canvas, self.paint.canvas_tilt);
                let canvas_texture = self.stack_texture.unwrap_or(self.texture_id);
                if let Some(projection) = projection {
                    paint_tilted_canvas(
                        &ui.painter().with_clip_rect(room),
                        canvas_texture,
                        uv,
                        projection,
                        true,
                    );
                } else {
                    ui.painter().with_clip_rect(room).image(
                        canvas_texture,
                        canvas,
                        uv,
                        Color32::WHITE,
                    );
                    ui.painter().with_clip_rect(room).rect_stroke(
                        canvas.expand(1.),
                        1.,
                        egui::Stroke::new(1., studio_style::BRONZE),
                        egui::StrokeKind::Outside,
                    );
                }
                if let Some(onion) = self.onion_texture() {
                    let painter = ui.painter().with_clip_rect(room);
                    let uv = Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.));
                    match projection {
                        Some(projection) => {
                            paint_tilted_canvas(&painter, onion, uv, projection, false)
                        }
                        None => drop(painter.image(onion, canvas, uv, Color32::WHITE)),
                    }
                }
                let active_pen = self
                    .stroke
                    .as_ref()
                    .is_some_and(|s| s.source == Source::Pen);
                let tip_pos = if active_pen {
                    self.cursor.map(|p| (p.to_vec2() / scale).to_pos2())
                } else {
                    ctx.pointer_latest_pos()
                        .or_else(|| self.cursor.map(|p| (p.to_vec2() / scale).to_pos2()))
                };
                let canvas_tip = tip_pos.and_then(|pos| {
                    self.to_surface(Surface::Canvas, (pos.to_vec2() * scale).to_pos2())
                });
                if self.pan_drag.is_some() || self.pen_pan_last.is_some() {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                } else if self.move_tool.on || self.slide_tool.on || self.camera_is_on() {
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                } else if self.note_tool || self.workbench.sampling {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                } else if canvas_tip.is_some() {
                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    if let Some(hover) = tip_pos.filter(|_| self.show_spinning_cursor) {
                        let now = Instant::now();
                        let dt = now
                            .saturating_duration_since(self.cursor_spin_last)
                            .as_secs_f32()
                            .min(0.05);
                        self.cursor_spin_last = now;
                        let painting = self.stroke.is_some();
                        let active_pressure = self.pressure.clamp(0.0, 1.0);
                        let omega = if painting {
                            1.2 + 14.0 * active_pressure.powf(1.4)
                        } else {
                            0.65
                        };
                        self.cursor_spin_phase =
                            (self.cursor_spin_phase + dt * omega) % std::f32::consts::TAU;
                        ctx.request_repaint();

                        let is_sketch = self.paint.layers.active == gpu::ActiveLayer::Sketch;
                        let canvas_radius = if is_sketch {
                            if painting {
                                stroke::contact_radius(
                                    Brush::Round,
                                    self.charcoal_size,
                                    active_pressure,
                                    false,
                                    false,
                                )
                            } else {
                                self.charcoal_size * 0.5
                            }
                        } else if self.splatter_selected {
                            if painting {
                                (self.splatter.droplet_size * 0.5)
                                    * (0.45 + 0.65 * active_pressure.clamp(0.05, 1.0))
                            } else {
                                self.splatter.droplet_size * 0.5
                            }
                        } else if self.ink_selected {
                            Dab::ink_radius(if painting { active_pressure } else { 0.87 })
                        } else {
                            let diameter = self.workbench.sizes[self.brush.size_index()];
                            if painting {
                                stroke::contact_radius(
                                    self.brush,
                                    diameter,
                                    active_pressure,
                                    self.brush == Brush::Round,
                                    true,
                                )
                            } else {
                                diameter * 0.5
                            }
                        };
                        let px_per_canvas = canvas.width() / self.paint.dims.width.max(1) as f32;
                        let r = canvas_radius * px_per_canvas;
                        if r >= 2.5 {
                            let dot_count = if r < 24.0 {
                                8
                            } else if r < 64.0 {
                                12
                            } else {
                                16
                            };
                            let alpha = if painting { 88 } else { 72 };
                            let gray = Color32::from_rgba_unmultiplied(132, 132, 132, alpha);
                            let has_oil_color = !is_sketch
                                && !self.ink_selected
                                && self.workbench.session.loads[self.brush.index()] > 0.005;
                            let mut paint_marks = egui::Mesh::with_texture(self.texture_id);
                            let uv = self.brush_color_uv(self.brush).center();
                            let tint = Color32::from_white_alpha(alpha);
                            let painter = ui.painter().with_clip_rect(room);
                            for i in 0..dot_count {
                                let theta = self.cursor_spin_phase
                                    + (i as f32) * std::f32::consts::TAU / dot_count as f32;
                                let offset = egui::vec2(theta.cos(), theta.sin());
                                let pt = if let (Some(projection), Some(tip)) =
                                    (projection, canvas_tip)
                                {
                                    let dims = egui::vec2(
                                        self.paint.dims.width as f32,
                                        self.paint.dims.height as f32,
                                    );
                                    let tip = tip.to_vec2() + self.plate_shift();
                                    projection.project((tip + offset * canvas_radius) / dims)
                                } else {
                                    hover + offset * r
                                };
                                if has_oil_color {
                                    // Retain a faint edge so even white paint reads on white canvas.
                                    painter.circle_stroke(pt, 2.3, egui::Stroke::new(0.65, gray));
                                    let first = paint_marks.vertices.len() as u32;
                                    for corner in 0..8 {
                                        let angle = corner as f32 * std::f32::consts::TAU / 8.0;
                                        let pos = pt + egui::vec2(angle.cos(), angle.sin()) * 1.95;
                                        paint_marks.vertices.push(egui::epaint::Vertex {
                                            pos,
                                            uv,
                                            color: tint,
                                        });
                                    }
                                    for corner in 1..7 {
                                        paint_marks.add_triangle(
                                            first,
                                            first + corner,
                                            first + corner + 1,
                                        );
                                    }
                                } else {
                                    painter.circle_filled(pt, 2.2, gray);
                                }
                            }
                            if has_oil_color {
                                painter.add(egui::Shape::mesh(paint_marks));
                            }
                        }
                    }
                }
                self.move_tool_overlay(
                    &ui.painter().with_clip_rect(room),
                    canvas,
                    projection,
                    canvas_tip,
                );
                let note_popup_rect = if self.agent_attachment.is_none() {
                    self.draw_note_pins(ui, room, canvas, projection)
                } else {
                    None
                };
                if let Some(nr) = note_popup_rect {
                    self.overlay = Some(physical_rect(ctx, nr));
                }
                if self.show_fps_hud {
                    let ms = self.paint_ms_ema.max(0.4);
                    let fps = (1000.0 / ms).min(999.0);
                    let tool: String = if self.paint.layers.active == gpu::ActiveLayer::Sketch {
                        if self.charcoal_erase {
                            "Eraser".into()
                        } else {
                            "Charcoal".into()
                        }
                    } else if self.splatter_selected {
                        if let Some(preset) = self.splatter.matching_preset() {
                            format!("Splatter ({})", preset.label())
                        } else {
                            "Splatter".into()
                        }
                    } else if self.ink_selected {
                        "Ink".into()
                    } else {
                        match self.brush {
                            Brush::Round => "Round",
                            Brush::Flat => "Flat",
                            Brush::Filbert => "Filbert",
                            Brush::Fan => "Fan",
                            Brush::PaletteKnife => "Knife",
                            Brush::SoftMop => "Soft Mop",
                        }
                        .into()
                    };
                    let gravity_tag = if self.gravity.enabled {
                        "  ·  Gravity"
                    } else {
                        ""
                    };
                    let text = format!(
                        "⚡ {fps:.0} FPS  ·  {ms:.2} ms  ·  {}×{}  ·  {tool}{gravity_tag}",
                        self.paint.dims.width, self.paint.dims.height
                    );
                    let pos = room.min + egui::vec2(12.0, 12.0);
                    let font = egui::FontId::monospace(12.5);
                    let galley = ui.painter().layout_no_wrap(
                        text,
                        font,
                        if ms <= 8.5 {
                            Color32::from_rgb(110, 231, 183)
                        } else if ms <= 16.7 {
                            Color32::from_rgb(252, 211, 77)
                        } else {
                            Color32::from_rgb(252, 165, 165)
                        },
                    );
                    let pill =
                        egui::Rect::from_min_size(pos, galley.size() + egui::vec2(18.0, 10.0));
                    let painter = ui.painter().with_clip_rect(room);
                    painter.rect_filled(
                        pill,
                        6.0,
                        Color32::from_rgba_unmultiplied(16, 18, 22, 210),
                    );
                    painter.rect_stroke(
                        pill,
                        6.0,
                        egui::Stroke::new(1.0, Color32::from_gray(75)),
                        egui::StrokeKind::Inside,
                    );
                    painter.galley(pos + egui::vec2(9.0, 5.0), galley, Color32::WHITE);
                }
                if self.dry_notice_until.is_some() {
                    self.draw_dry_notice(ui, room, canvas);
                }
            });
        if self.agent_attachment.is_none() {
            self.move_tool_ui(ctx);
            self.pigment_info_ui(ctx);
            self.sheen_menu_ui(ctx);
            self.guide_ui(ctx);
            self.notes_manager_ui(ctx);
            self.new_painting_ui(ctx);
            self.texture_set_ui(ctx);
            self.gif_export_ui(ctx);
            self.film_export_ui(ctx);
            self.in_betweens_ui(ctx);
        }

        if self.workbench.lighting != prev_lighting
            || self.paint.neural_gloss != prev_neural_gloss
            || self.paint.reflection_only != prev_reflection_only
            || self.paint.metal_preview != prev_metal
            || self.paint.mica_thickness_nm != prev_mica_thickness
            || self.paint.canvas_tilt != prev_canvas_tilt
        {
            self.paint.lighting = self.workbench.lighting;
            self.commands.push(Command::Dab(Dab::operation(
                self.paint.dims.canvas_bounds(),
                1,
            )));
            self.window.request_redraw();
        }
        // The first outside press dismisses the menu, even over the palette.
        if self.inspection.open {
            if let Some(panel) = self.inspection.rect {
                let panel = physical_rect(ctx, panel);
                self.overlay = Some(self.overlay.map_or(panel, |r| r.union(panel)));
            }
        }
        if menu_open {
            self.overlay = Some(Rect::EVERYTHING);
        }
        self.update_pen_regions();
    }

    fn workbench_ui(&mut self, ui: &mut egui::Ui) {
        if let Some(readback) = &self.load_readback {
            let _ = self.device.poll(wgpu::Maintain::Poll);
            match readback.try_recv() {
                Ok(Ok(bytes)) => {
                    for brush in Brush::ALL {
                        let lanes = brush.load_lanes();
                        let mass: f32 = bytes[lanes.start as usize * gpu::PIGMENT_BYTES
                            ..lanes.end as usize * gpu::PIGMENT_BYTES]
                            .chunks_exact(gpu::PIGMENT_BYTES)
                            .flat_map(|p| p[..32].chunks_exact(4))
                            .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
                            .sum();
                        self.workbench.session.loads[brush.index()] =
                            (mass / 184_000.).clamp(0., 1.);
                    }
                    self.load_readback = None;
                }
                Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.load_readback = None
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint(),
            }
        }

        if ui.available_width() >= 495. {
            self.reveal_jar = None;
            ui.columns(2, |columns| {
                self.pigment_dock_ui(&mut columns[0]);
                self.paint_dock_ui(&mut columns[1]);
            });
        } else {
            if self.reveal_jar.is_some() {
                self.compact_pigments = true;
            }
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.compact_pigments, false, "Paint");
                ui.selectable_value(&mut self.compact_pigments, true, "Pigments");
            });
            ui.separator();
            if self.compact_pigments {
                studio_style::section().show(ui, |ui| self.brush_essentials_ui(ui));
                self.pigment_dock_ui(ui);
            } else {
                self.paint_dock_ui(ui);
            }
        }
    }

    fn pigment_dock_ui(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("pigment_dock")
            .drag_to_scroll(false)
            .auto_shrink([false, false])
            .show(ui, |ui| self.pigment_controls_ui(ui));
    }

    fn paint_dock_ui(&mut self, ui: &mut egui::Ui) {
        // Leave room for the rack even when the window is near its minimum height.
        let pin_palette = ui.available_height() >= ui.available_width() * 0.5 + 330.;
        if pin_palette {
            self.palette_and_brush_care_ui(ui);
        }
        egui::ScrollArea::vertical()
            .id_salt("paint_dock")
            .drag_to_scroll(false)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if !pin_palette {
                    self.palette_and_brush_care_ui(ui);
                }
                self.paint_controls_ui(ui);
            });
    }

    fn palette_and_brush_care_ui(&mut self, ui: &mut egui::Ui) {
        studio_style::section().show(ui, |ui| self.mixing_palette_ui(ui));
        studio_style::section().show(ui, |ui| self.brush_essentials_ui(ui));
    }

    fn pigment_controls_ui(&mut self, ui: &mut egui::Ui) {
        studio_style::section().show(ui, |ui| {
            ui.heading("Atelier Rack");
            self.atelier_rack_ui(ui);
            self.custom_jars_ui(ui);
        });
    }

    fn paint_controls_ui(&mut self, ui: &mut egui::Ui) {
        studio_style::section().show(ui, |ui| self.brush_controls_ui(ui));
        studio_style::section().show(ui, |ui| {
            self.plates_ui(ui);
            self.layers_ui(ui);
            self.studio_settings_ui(ui);
        });
    }

    fn mixing_palette_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Mixing palette");
        ui.add_space(4.);
        let width = ui.available_width();
        let (palette, _) =
            ui.allocate_exact_size(egui::vec2(width, width * 0.5), egui::Sense::hover());
        ui.painter().image(
            self.texture_id,
            palette,
            gpu::atlas_uv_dims(self.paint.dims.palette_bounds(), self.paint.dims),
            Color32::WHITE,
        );
        ui.painter().rect_stroke(
            palette,
            2.,
            egui::Stroke::new(1., studio_style::BRONZE),
            egui::StrokeKind::Inside,
        );
        let edge_y = palette.top() + palette.height() * 0.25;
        let line = egui::Stroke::new(1.0_f32, Color32::from_gray(215));
        ui.painter().hline(palette.x_range(), edge_y, line);
        for slot in 1..8 {
            let x = palette.left() + palette.width() * slot as f32 / 8.;
            ui.painter().vline(x, palette.top()..=edge_y, line);
        }
        let visible = palette.intersect(ui.clip_rect());
        // Hit-test the visible portion but retain the uncut rectangle for mapping.
        if visible.is_positive() {
            self.palette = Some(physical_rect(ui.ctx(), palette));
            self.palette_clip = Some(physical_rect(ui.ctx(), visible));
        }
        if ui.rect_contains_pointer(palette) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }

        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(!self.placement_pending, |ui| {
                    workbench_art::fill_jar_button(ui, self.workbench.sampling)
                })
                .inner
                .on_hover_text(
                    "Then tap a mixed color on the canvas or palette to fill a custom jar",
                )
                .clicked()
            {
                self.workbench.sampling = !self.workbench.sampling;
                self.workbench_status.clear();
            }
            if ui
                .add_enabled(!self.placement_pending, egui::Button::new("Clear palette"))
                .clicked()
            {
                self.end_stroke();
                self.snapshot();
                self.commands.push(Command::Clear(Surface::Palette));
            }
        });
        if self.workbench.sampling {
            ui.label("Tap a color on the canvas or palette to fill a jar.");
        }
        if !self.workbench_status.is_empty() {
            ui.label(&self.workbench_status);
        }
    }

    fn atelier_rack_ui(&mut self, ui: &mut egui::Ui) {
        ui.strong("Metallic & Interference");
        ui.horizontal_wrapped(|ui| {
            for (label, metal, color) in [
                ("Gold", gpu::Metal::Gold, Color32::from_rgb(235, 190, 94)),
                ("Silver", gpu::Metal::Silver, Color32::from_rgb(205, 215, 226)),
                ("Pearl Gold", gpu::Metal::PearlGold, Color32::from_rgb(240, 212, 165)),
                ("Interference Violet", gpu::Metal::InterferenceViolet, Color32::from_rgb(206, 162, 232)),
                ("Peacock Teal", gpu::Metal::PeacockTeal, Color32::from_rgb(138, 216, 208)),
            ] {
                if ui.button(egui::RichText::new(label).strong().color(color)).on_hover_text("Dip the current brush. Wipe first for pure metal/mica or dip into other colors to mix.").clicked(){
                    self.paint.metal_preview = gpu::MetalPreview::Off;
                    self.workbench.lighting.enabled = true;
                    self.dip_from_jar(BrushService::DipMetal(metal, None));
                }
            }
        });
        let gap = 8.;
        let width = ui.available_width();
        let columns = if width >= 366. { 2 } else { 1 };
        let tile_width = (width - gap * (columns - 1) as f32) / columns as f32;
        for group in cabinet::PigmentGroup::VISIBLE_IN_STUDIO {
            ui.add_space(6.);
            ui.strong(egui::RichText::new(group.title()).size(15.));
            egui::Grid::new(group.title())
                .num_columns(columns)
                .spacing([gap, 4.])
                .show(ui, |ui| {
                    for (row_index, (slot, pigment)) in cabinet::PIGMENTS
                        .iter()
                        .enumerate()
                        .filter(|(_, pigment)| pigment.group == group)
                        .enumerate()
                    {
                        ui.push_id(pigment.id, |ui| {
                            self.pigment_tile(ui, tile_width, slot, pigment);
                        });
                        if (row_index + 1) % columns == 0 {
                            ui.end_row();
                        }
                    }
                });
        }
    }

    fn pigment_tile(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        slot: usize,
        pigment: &'static cabinet::PigmentDef,
    ) {
        let jar_size = egui::vec2(35., 23.);
        let info_width = 35.;
        let chip_width = 30.;
        let padding = 5.;
        let name_x = jar_size.x + 2. * padding;
        let name_width = (width - info_width - chip_width - name_x - padding).max(1.);
        let name_color = studio_style::TEXT;
        let name = ui.painter().layout(
            pigment.name.to_owned(),
            egui::FontId::proportional(13.),
            name_color,
            name_width,
        );
        let height = (name.size().y + 8.).max(34.);
        let (tile, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        let dip_rect =
            Rect::from_min_max(tile.min, tile.max - egui::vec2(info_width + chip_width, 0.));
        let dip = ui.interact(dip_rect, ui.id().with("dip"), egui::Sense::click());
        dip.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, pigment.name));
        let visuals = ui.style().interact(&dip);
        let card = dip_rect.shrink(1.);
        ui.painter().rect_filled(card, 5., visuals.weak_bg_fill);
        ui.painter()
            .rect_stroke(card, 5., visuals.bg_stroke, egui::StrokeKind::Inside);
        let jar = Rect::from_min_size(
            egui::pos2(tile.left() + padding, tile.center().y - jar_size.y * 0.5),
            jar_size,
        );
        let [r, g, b] = pigment::rgb(pigment.recipe);
        workbench_art::pigment_swatch(ui.painter(), jar, Color32::from_rgb(r, g, b));
        let name_pos = egui::pos2(tile.left() + name_x, tile.center().y - name.size().y * 0.5);
        ui.painter().galley(name_pos, name, name_color);
        if dip
            .on_hover_text("Dip the selected part of the brush")
            .clicked()
        {
            self.dip_from_jar(BrushService::DipRack(slot));
        }

        let chip_rect = Rect::from_min_max(
            egui::pos2(dip_rect.right() + 1., tile.top() + 2.),
            egui::pos2(dip_rect.right() + chip_width, tile.bottom() - 2.),
        );
        let chip = ui.interact(chip_rect, ui.id().with("sheen"), egui::Sense::click());
        let level = self.pigment_sheen.level(pigment);
        let edited = self.pigment_sheen.is_overridden(pigment);
        chip.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("{} sheen: {}", pigment.name, level.label()),
            )
        });
        let open = self
            .sheen_menu
            .is_some_and(|(open, _)| open.id == pigment.id);
        paint_sheen_chip(ui, chip_rect, level, edited, open || chip.hovered());
        if chip
            .on_hover_text(format!(
                "Sheen: {}. Applies to the next dip.",
                level.label()
            ))
            .clicked()
        {
            self.sheen_menu = if open {
                None
            } else {
                Some((pigment, chip_rect))
            };
            audio::play(audio::Sound::BrassClick);
        }

        let info_rect = Rect::from_min_max(
            egui::pos2(chip_rect.right() + 1., tile.top() + 2.),
            tile.max - egui::Vec2::splat(2.),
        );
        let mut info = ui.new_child(egui::UiBuilder::new().max_rect(info_rect).layout(
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
        ));
        if info
            .add(
                egui::Button::new("Info")
                    .small()
                    .frame(false)
                    .wrap_mode(egui::TextWrapMode::Extend),
            )
            .on_hover_text(format!("About {}", pigment.name))
            .clicked()
        {
            self.selected_dossier = Some(pigment);
            audio::play(audio::Sound::BrassClick);
        }
    }

    fn custom_jars_ui(&mut self, ui: &mut egui::Ui) {
        let reveal_jar = self.reveal_jar.take();
        ui.separator();
        ui.strong("Custom jars");
        let custom_count = self.workbench.session.jars.iter().filter(|&&o| o).count();
        if custom_count == 0 {
            ui.label(
                egui::RichText::new(
                    "No custom jars. Click \"Fill Jar\" above and tap a color on the canvas or palette to save it.",
                )
                .weak()
                .italics(),
            );
        } else {
            for (slot, occupied) in self.workbench.session.jars.into_iter().enumerate() {
                if !occupied {
                    continue;
                }
                let row = ui.horizontal(|ui| {
                    let (jar, icon) =
                        ui.allocate_exact_size(egui::vec2(27., 24.), egui::Sense::click());
                    workbench_art::jar(
                        ui.painter(),
                        jar,
                        self.texture_id,
                        gpu::atlas_uv_dims(self.paint.dims.swatch_bounds(slot), self.paint.dims),
                    );
                    let name = format!("Jar {}", slot + 1);
                    let dip = ui
                        .small_button(&name)
                        .on_hover_text("Dip active brush (+25% load)");
                    if icon
                        .on_hover_text(format!("Dip into {name} (+25% load)"))
                        .clicked()
                        || dip.clicked()
                    {
                        self.dip_from_jar(BrushService::DipCustom(slot));
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text(format!("Empty {name}"))
                        .clicked()
                    {
                        self.end_stroke();
                        self.snapshot();
                        self.workbench.session.jars[slot] = false;
                        self.commands.push(Command::RemoveSwatch(slot));
                        self.workbench_status = format!("Emptied {name}.");
                    }
                });
                if reveal_jar == Some(slot) {
                    row.response.scroll_to_me(None);
                }
            }
        }
    }

    fn brush_controls_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Brush rack");
        let card_width = ((ui.available_width() - ui.spacing().item_spacing.x) * 0.5).floor();
        for row in [
            [(Brush::Round, "Round"), (Brush::Flat, "Flat")],
            [(Brush::Filbert, "Filbert"), (Brush::Fan, "Fan")],
            [(Brush::PaletteKnife, "Knife"), (Brush::SoftMop, "Soft Mop")],
        ] {
            ui.horizontal(|ui| {
                for (brush, name) in row {
                    self.brush_card(ui, card_width, brush, name);
                }
            });
        }
        if self.brush == Brush::Flat
            && self.paint.layers.active == gpu::ActiveLayer::Paint
            && !self.ink_selected
            && !self.splatter_selected
        {
            self.flat_load_ui(ui);
        }
        ui.horizontal_wrapped(|ui| {
            let splat_on =
                self.paint.layers.active == gpu::ActiveLayer::Paint && self.splatter_selected;
            if ui
                .selectable_label(splat_on, "Splatter")
                .on_hover_text("Jackson Pollock Splatter / Sling tool: slow pour = beaded strings, fast whip = flung droplets using your active pigment mix.")
                .clicked()
            {
                self.end_stroke();
                self.paint.layers.active = gpu::ActiveLayer::Paint;
                self.ink_selected = false;
                self.splatter_selected = true;
            }
            let ink_on = self.paint.layers.active == gpu::ActiveLayer::Paint && self.ink_selected;
            if ui
                .selectable_label(ink_on, "Ink Pen")
                .on_hover_text("Draw lightly for a fine line. Press and pause to make ink drip.")
                .clicked()
            {
                self.end_stroke();
                self.paint.layers.active = gpu::ActiveLayer::Paint;
                self.splatter_selected = false;
                self.ink_selected = true;
            }
            let sketch_on = self.paint.layers.active == gpu::ActiveLayer::Sketch;
            if ui
                .selectable_label(sketch_on && !self.charcoal_erase, "Charcoal")
                .on_hover_text("Sketch with charcoal pencil on the Sketch Layer.")
                .clicked()
            {
                self.end_stroke();
                self.paint.layers.active = gpu::ActiveLayer::Sketch;
                self.paint.layers.sketch_visible = true;
                self.charcoal_erase = false;
            }
            if ui
                .selectable_label(sketch_on && self.charcoal_erase, "Eraser")
                .on_hover_text("Erase charcoal on the Sketch Layer.")
                .clicked()
            {
                self.end_stroke();
                self.paint.layers.active = gpu::ActiveLayer::Sketch;
                self.paint.layers.sketch_visible = true;
                self.charcoal_erase = true;
            }
        });
        if self.paint.layers.active == gpu::ActiveLayer::Paint
            && self.splatter_selected
            && !self.ink_selected
        {
            ui.group(|ui| {
                ui.strong("🎨 Pollock Splatter / Sling");
                let active_preset = self.splatter.matching_preset();
                ui.horizontal_wrapped(|ui| {
                    for preset in splatter::SplatterPreset::ALL {
                        let selected = active_preset == Some(preset);
                        if ui
                            .selectable_label(selected, preset.label())
                            .on_hover_text(preset.tooltip())
                            .clicked()
                        {
                            self.splatter = preset.settings();
                        }
                    }
                });
                ui.add(
                    egui::Slider::new(&mut self.splatter.viscosity, 0.05..=1.0).text("Viscosity"),
                )
                .on_hover_text(
                    "Low = fine mist & wide scatter; High = thick poured enamel strings",
                );
                ui.add(
                    egui::Slider::new(&mut self.splatter.sling_throw, 0.0..=2.0)
                        .text("Sling / Throw"),
                )
                .on_hover_text("How far fast flicks & whips fling paint ahead of the cursor");
                ui.add(
                    egui::Slider::new(&mut self.splatter.spray_density, 0.2..=2.0)
                        .text("Spray Density"),
                );
                ui.horizontal(|ui| {
                    if ui.small_button("↺ Reset").clicked() {
                        self.splatter = splatter::SplatterSettings::default();
                    }
                    ui.checkbox(&mut self.gravity.enabled, "Gravity Drip")
                        .on_hover_text("Let splattered paint run & drip in real time");
                });
            });
        }
        if self.paint.layers.active == gpu::ActiveLayer::Paint
            && !self.ink_selected
            && !self.splatter_selected
            && self.brush.is_directional()
        {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.auto_follow, "Auto-follow")
                    .on_hover_text(
                        "Automatically rotate directional brushes along your stroke path.",
                    );
                ui.add_enabled_ui(!self.auto_follow, |ui| {
                    ui.add(
                        egui::Slider::new(&mut self.workbench.angle, 0.0..=180.0)
                            .text("Angle")
                            .suffix("°")
                            .integer(),
                    )
                    .on_hover_text("Manual angle when Auto-follow is off.");
                });
            });
        }
        ui.add(egui::ProgressBar::new(self.pressure).text(format!(
            "Pressure {}%",
            (self.pressure * 100.).round() as u32
        )));
        if self.paint.layers.active == gpu::ActiveLayer::Sketch {
            ui.label("Sketching on Sketch Layer (charcoal & eraser).");
        } else if self.ink_selected {
            ui.label("Press and pause to make ink drip.");
        }
    }

    fn brush_essentials_ui(&mut self, ui: &mut egui::Ui) {
        let sketch = self.paint.layers.active == gpu::ActiveLayer::Sketch;
        let ink = !sketch && self.ink_selected;
        let size = if ink {
            None
        } else if sketch {
            Some((&mut self.charcoal_size, 2.0..=64.0))
        } else if self.splatter_selected {
            Some((&mut self.splatter.droplet_size, 4.0..=128.0))
        } else {
            Some((
                &mut self.workbench.sizes[self.brush.size_index()],
                4.0..=300.0,
            ))
        };
        let size_ui = |ui: &mut egui::Ui| {
            ui.label("Size");
            if let Some((size, range)) = size {
                ui.add(egui::Slider::new(size, range).suffix(" px").integer());
            } else {
                ui.weak("Pressure controlled");
            }
        };
        let show_spinning_cursor = &mut self.show_spinning_cursor;
        let cursor_ui = |ui: &mut egui::Ui| {
            ui.checkbox(show_spinning_cursor, "Spinning cursor")
                .on_hover_text("Show the spinning brush-size dots on the canvas.");
        };
        let row_height = ui.spacing().interact_size.y + ui.spacing().button_padding.y * 2.;
        if ui.available_width() >= 304. {
            egui::containers::Sides::new()
                .height(row_height)
                .show(ui, size_ui, cursor_ui);
        } else {
            ui.horizontal(|ui| {
                ui.set_min_height(row_height);
                size_ui(ui);
            });
            egui::containers::Sides::new().show(ui, |_| {}, cursor_ui);
        }
        let can_clean = !sketch && !ink && ui.is_enabled();
        ui.add_enabled_ui(can_clean, |ui| {
            ui.horizontal(|ui| {
                let (rag, _) = ui.allocate_exact_size(egui::vec2(72., 25.), egui::Sense::hover());
                workbench_art::rag(
                    ui.painter(),
                    rag,
                    self.texture_id,
                    self.paint.dims,
                    self.rag_stain,
                );
                let visible = rag.intersect(ui.clip_rect());
                if can_clean && visible.is_positive() {
                    self.rag = Some(physical_rect(ui.ctx(), visible));
                }
                ui.label("Wipe rag")
                    .on_hover_text("Swipe to wipe off 10% load.");
            });
            if ui
                .add_sized(
                    egui::vec2(ui.available_width(), 44.),
                    egui::Button::new("Clean brush"),
                )
                .on_hover_text("Completely remove all paint from active brush")
                .clicked()
            {
                self.clean_brush();
            }
        });
    }

    fn layers_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        let active = match self.paint.layers.active {
            gpu::ActiveLayer::Paint => "Paint",
            gpu::ActiveLayer::Sketch => "Sketch",
        };
        let header = egui::CollapsingHeader::new(format!("Layers · {active}")).id_salt("layers");
        header.show(ui, |ui| {
            let mut refresh = false;

            ui.horizontal(|ui| {
                let eye = if self.paint.layers.paint_visible {
                    "👁"
                } else {
                    "—"
                };
                if ui
                    .small_button(eye)
                    .on_hover_text("Toggle Paint Layer")
                    .clicked()
                {
                    self.paint.layers.paint_visible = !self.paint.layers.paint_visible;
                    refresh = true;
                }
                let active = self.paint.layers.active == gpu::ActiveLayer::Paint;
                if ui.selectable_label(active, "Paint (Oil & Ink)").clicked() {
                    self.end_stroke();
                    self.paint.layers.active = gpu::ActiveLayer::Paint;
                }
            });

            ui.horizontal(|ui| {
                let eye = if self.paint.layers.sketch_visible {
                    "👁"
                } else {
                    "—"
                };
                if ui
                    .small_button(eye)
                    .on_hover_text("Toggle Sketch Layer")
                    .clicked()
                {
                    self.paint.layers.sketch_visible = !self.paint.layers.sketch_visible;
                    refresh = true;
                }
                let active = self.paint.layers.active == gpu::ActiveLayer::Sketch;
                if ui.selectable_label(active, "Sketch (Charcoal)").clicked() {
                    self.end_stroke();
                    self.paint.layers.active = gpu::ActiveLayer::Sketch;
                }
                let on_board = !self.plates.on_glass();
                if ui
                    .add_enabled(on_board, egui::Button::new("Clear").small())
                    .on_disabled_hover_text("Charcoal belongs to the board. Select it first.")
                    .clicked()
                {
                    self.end_stroke();
                    self.snapshot();
                    self.recording.events.push(RecordedEvent::ClearSketch);
                    self.commands.push(Command::ClearSketch);
                }
            });
            if ui
                .add(
                    egui::Slider::new(&mut self.paint.layers.sketch_opacity, 0.0..=1.0)
                        .text("Sketch Opacity"),
                )
                .changed()
            {
                refresh = true;
            }

            ui.horizontal(|ui| {
                let eye = if self.paint.layers.reference_visible {
                    "👁"
                } else {
                    "—"
                };
                if ui
                    .add_enabled(
                        self.paint.layers.has_reference,
                        egui::Button::new(eye).small(),
                    )
                    .on_hover_text("Toggle Reference Layer (R)")
                    .clicked()
                {
                    self.paint.layers.reference_visible = !self.paint.layers.reference_visible;
                    refresh = true;
                }
                ui.label("Reference");
                if self.paint.layers.has_reference && ui.small_button("Clear").clicked() {
                    self.recording.events.push(RecordedEvent::ClearReference);
                    self.commands.push(Command::ClearReference);
                }
            });
            if self.paint.layers.has_reference
                && ui
                    .add(
                        egui::Slider::new(&mut self.paint.layers.reference_opacity, 0.0..=1.0)
                            .text("Ref Opacity"),
                    )
                    .changed()
            {
                refresh = true;
            }

            if refresh {
                self.commands
                    .push(Command::Dab(Dab::operation(Surface::Canvas.bounds(), 1)));
            }
        });
    }

    fn studio_settings_ui(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.collapsing("💡 3D Impasto & Studio Light", |ui| {
            ui.checkbox(&mut self.workbench.lighting.enabled, "Enable 3D Relief")
                .on_hover_text("Toggle 3D impasto thickness, canvas weave relief, and raking studio light on the canvas");
            if self.workbench.lighting.enabled {
                ui.label("Metal preview");
                ui.horizontal_wrapped(|ui| {
                    use gpu::MetalPreview::*;
                    for (label,mode) in [("Off",Off),("Gold",Gold),("Silver",Silver),("Mica",Mica)] {
                        ui.selectable_value(&mut self.paint.metal_preview,mode,label);
                    }
                });
                if self.paint.metal_preview == gpu::MetalPreview::Mica {
                    ui.add(
                        egui::Slider::new(&mut self.paint.mica_thickness_nm, 70.0..=220.0)
                            .suffix(" nm")
                            .text("Film thickness"),
                    );
                }
                if self.paint.metal_preview != gpu::MetalPreview::Off {
                    ui.weak("All painted areas. Preview only, not saved in the project.");
                }
                ui.checkbox(&mut self.paint.reflection_only, "Reflection only")
                    .on_hover_text("Inspect reflected studio light without pigment body color.");
                ui.checkbox(&mut self.paint.neural_gloss, "Neural gloss")
                    .on_hover_text("Use the neural appearance models for oil highlights and brushed metallic flakes. On by default; start with --conventional-gloss to disable.");
                ui.add(
                    egui::Slider::new(&mut self.workbench.lighting.impasto_depth, 0.0..=2.0)
                        .text("Impasto Depth"),
                ).on_hover_text("Scale of physical paint ridge height and bristle furrows");
                ui.add(
                    egui::Slider::new(&mut self.workbench.lighting.canvas_weave, 0.0..=1.0)
                        .text("Canvas Weave"),
                ).on_hover_text("Tactile primed linen weave texture strength on canvas");
                ui.add(
                    egui::Slider::new(&mut self.workbench.lighting.specular_sheen, 0.0..=2.0)
                        .text("Bristle Sheen"),
                ).on_hover_text("Wet oil gloss and bristle crest specular reflection intensity");
                ui.add(
                    egui::Slider::new(&mut self.workbench.lighting.light_angle_deg, 0.0..=360.0)
                        .text("Light Azimuth")
                        .suffix("°"),
                ).on_hover_text("Azimuth direction of the studio raking light (315° is classical top-left)");
                ui.add(
                    egui::Slider::new(&mut self.workbench.lighting.light_elevation_deg, 15.0..=75.0)
                        .text("Elevation")
                        .suffix("°"),
                ).on_hover_text("Raking angle of light above the canvas plane (lower angles cast longer relief shadows)");
                if ui
                    .button("↺ Reset to North Light")
                    .on_hover_text("Reset to standard studio raking light (315° NW, 45° elevation)")
                    .clicked()
                {
                    self.workbench.lighting.light_angle_deg = 315.0;
                    self.workbench.lighting.light_elevation_deg = 45.0;
                    self.workbench.lighting.impasto_depth = 1.0;
                    self.workbench.lighting.canvas_weave = 0.35;
                    self.workbench.lighting.specular_sheen = 1.0;
                }
            }
        });

        ui.separator();
        ui.collapsing("🌊 Gravity & Viscosity", |ui| {
            ui.checkbox(&mut self.gravity.enabled, "Enable Gravity")
                .on_hover_text("Simulate real-time gravity drip and flow on wet canvas paint (conserves all 8 pigment channels)");
            ui.horizontal_wrapped(|ui| {
                for (label, visc) in [
                    ("Heavy Oil", 1.0_f32),
                    ("Soft Body Honey", 0.72),
                    ("Fluid Enamel", 0.45),
                    ("Polished", 0.30),
                    ("Watery", 0.16),
                    ("Ink-like", 0.06),
                ] {
                    let selected = (self.gravity.viscosity - visc).abs() < 0.02;
                    if ui.selectable_label(selected, label).clicked() {
                        self.gravity.viscosity = visc;
                    }
                }
            });
            ui.add(
                egui::Slider::new(&mut self.gravity.strength, 0.0..=1.0)
                    .text("Gravity"),
            )
            .on_hover_text("Flow speed of wet paint under gravity (1.0 = full 1G)");
            ui.add(
                egui::Slider::new(&mut self.gravity.viscosity, 0.0..=1.0)
                    .text("Viscosity"),
            )
            .on_hover_text("1.0 = thick oil that holds its shape; lower values drip and self-arrest as the film thins");
            ui.add(
                egui::Slider::new(&mut self.gravity.angle_deg, 0.0..=360.0)
                    .text("Tilt Angle")
                    .suffix("°"),
            )
            .on_hover_text("Direction of gravity on the canvas (90° = straight down)");
            if ui
                .button("↓ Reset Down (90°)")
                .on_hover_text("Reset gravity to straight down (90°), 1.0 Gravity, and 1.0 Heavy Oil viscosity")
                .clicked()
            {
                self.gravity.angle_deg = 90.0;
                self.gravity.strength = 1.0;
                self.gravity.viscosity = 1.0;
            }
        });

        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button("Get to know your blue").clicked() {
                self.workbench.guide = None;
                self.workbench.zorn_exercise = false;
                self.workbench.exercise = true;
            }
            if ui.button("Get to know your Zorn").clicked() {
                self.workbench.guide = None;
                self.workbench.exercise = false;
                self.workbench.zorn_exercise = true;
            }
        });

        if self.exporting.is_some() {
            ui.label("Exporting PNG…");
        } else if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }

    fn flat_load_ui(&mut self, ui: &mut egui::Ui) {
        use gpu::BrushLane::{Left, Middle, Right};
        ui.horizontal(|ui| {
            ui.strong("Flat brush load");
            ui.selectable_value(&mut self.flat_dip_lane, None, "All");
        });
        ui.columns(3, |columns| {
            for (index, (lane, label)) in [(Left, "Left"), (Middle, "Middle"), (Right, "Right")]
                .into_iter()
                .enumerate()
            {
                let ui = &mut columns[index];
                let size = egui::vec2(ui.available_width(), 24.);
                let selected = self.flat_dip_lane == Some(lane);
                if ui
                    .add_sized(size, egui::Button::new(label).selected(selected))
                    .on_hover_text("Dip only this lane from a pigment or jar")
                    .clicked()
                {
                    self.flat_dip_lane = Some(lane);
                }
                let (meter, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 12.),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(meter, 2., Color32::from_gray(22));
                ui.painter().image(
                    self.texture_id,
                    meter,
                    self.flat_load_uv(index as u32),
                    Color32::WHITE,
                );
                if ui
                    .small_button("Clean")
                    .on_hover_text(format!("Clean the {label} lane"))
                    .clicked()
                {
                    self.clean_flat_lane(lane);
                }
            }
        });
    }

    fn flat_load_uv(&self, index: u32) -> Rect {
        let [x, y, width, _] = self.paint.dims.flat_load_meters();
        gpu::atlas_uv_dims([x, y + index, width, 1], self.paint.dims)
    }

    fn brush_color_uv(&self, brush: Brush) -> Rect {
        let lane = brush.load_start() + u32::from(brush.is_directional());
        gpu::atlas_uv_dims([512 + lane, self.paint.dims.height, 1, 1], self.paint.dims)
    }

    fn brush_card(&mut self, ui: &mut egui::Ui, width: f32, brush: Brush, name: &str) {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 80.), egui::Sense::hover());
        let mut card_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        card_ui.set_clip_rect(ui.clip_rect().intersect(rect));
        let ui = &mut card_ui;
        let response = ui.interact(
            Rect::from_min_size(rect.min, egui::vec2(width, 55.)),
            response.id.with("select"),
            egui::Sense::click(),
        );
        let selected = self.paint.layers.active == gpu::ActiveLayer::Paint
            && !self.ink_selected
            && !self.splatter_selected
            && self.brush == brush;
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, name)
        });
        let painter = ui.painter();
        let fill = if selected {
            studio_style::TEAL_FILL
        } else {
            ui.style().interact(&response).weak_bg_fill
        };
        let border = if selected {
            egui::Stroke::new(1., studio_style::TEAL)
        } else {
            ui.style().interact(&response).bg_stroke
        };
        painter.rect(rect, 6., fill, border, egui::StrokeKind::Inside);

        let load = self.workbench.session.loads[brush.index()].clamp(0., 1.);
        workbench_art::brush(
            painter,
            egui::pos2(rect.center().x - 37., rect.top() + 1.),
            brush,
            self.texture_id,
            self.paint.dims,
            if brush == Brush::Flat { 1. } else { load },
        );
        let content_x = rect.left() + 8.;
        painter.text(
            egui::pos2(content_x, rect.top() + 29.),
            egui::Align2::LEFT_TOP,
            name,
            egui::FontId::proportional(14.),
            studio_style::TEXT,
        );
        let track = Rect::from_min_max(
            egui::pos2(content_x, rect.top() + 49.),
            egui::pos2(rect.right() - 8., rect.top() + 53.),
        );
        painter.rect_filled(track, 2., Color32::from_gray(22));
        if brush == Brush::Flat {
            let lane_width = (track.width() - 4.) / 3.;
            for lane in 0..3 {
                let min = track.min + egui::vec2(lane as f32 * (lane_width + 2.), 0.);
                let meter = Rect::from_min_size(min, egui::vec2(lane_width, track.height()));
                painter.image(
                    self.texture_id,
                    meter,
                    self.flat_load_uv(lane),
                    Color32::WHITE,
                );
            }
        } else if load > 0.005 {
            let fill_width = (track.width() * load).max(2.);
            let fill_rect = Rect::from_min_size(track.min, egui::vec2(fill_width, track.height()));
            painter.rect_filled(fill_rect, 2., Color32::from_gray(97));
            painter.image(
                self.texture_id,
                fill_rect,
                self.brush_color_uv(brush),
                Color32::WHITE,
            );
        }

        let load_pct = (load * 100.0).round() as u32;
        let status = if load_pct == 0 {
            "Empty".to_owned()
        } else {
            format!("{load_pct}%")
        };
        if brush != Brush::Flat {
            painter.text(
                egui::pos2(rect.right() - 8., rect.top() + 37.),
                egui::Align2::RIGHT_CENTER,
                status,
                egui::FontId::proportional(11.),
                studio_style::MUTED,
            );
        }

        let flow_rect = Rect::from_min_max(
            rect.min + egui::vec2(7., 56.),
            rect.max - egui::vec2(29., 2.),
        );
        let mut enabled = self.workbench.session.auto_flow[brush.index()];
        if ui
            .put(flow_rect, egui::Checkbox::new(&mut enabled, "Auto Flow"))
            .changed()
        {
            self.end_stroke();
            self.snapshot();
            self.workbench.session.auto_flow[brush.index()] = enabled;
            self.workbench_status = if enabled && !self.workbench.session.feed_ready[brush.index()]
            {
                format!("{name} · Auto Flow on. Dip to choose paint.")
            } else {
                format!("{name} · Auto Flow {}.", if enabled { "on" } else { "off" })
            };
            self.recording.events.push(RecordedEvent::AutoFlow {
                brush: brush.into(),
                enabled,
            });
            self.commands.push(Command::AutoFlow(brush, enabled));
            if enabled && self.workbench.session.feed_ready[brush.index()] {
                self.workbench.session.loads[brush.index()] = 1.0;
            }
        }
        let feed_rect = Rect::from_min_size(
            rect.right_bottom() - egui::vec2(25., 23.),
            egui::vec2(16., 16.),
        );
        let feed_ready = self.workbench.session.feed_ready[brush.index()];
        if feed_ready {
            ui.painter().image(
                self.texture_id,
                feed_rect,
                gpu::atlas_uv_dims(
                    [532 + brush.index() as u32, self.paint.dims.height, 1, 1],
                    self.paint.dims,
                ),
                Color32::WHITE,
            );
        }
        ui.interact(feed_rect, response.id.with("feed"), egui::Sense::hover())
            .on_hover_text(if feed_ready {
                "Auto Flow supply color"
            } else {
                "Dip to choose paint"
            });

        if response
            .on_hover_text(format!("{name} · {load_pct}% loaded"))
            .clicked()
        {
            self.end_stroke();
            self.paint.layers.active = gpu::ActiveLayer::Paint;
            self.ink_selected = false;
            self.splatter_selected = false;
            self.brush = brush;
            self.leave_plate_tools();
        }
    }

    fn draw_note_pins(
        &mut self,
        ui: &mut egui::Ui,
        room: Rect,
        canvas: Rect,
        projection: Option<CanvasProjection>,
    ) -> Option<Rect> {
        let mut clicked_pin = None;
        let dims = egui::vec2(self.paint.dims.width as f32, self.paint.dims.height as f32);
        let screen_point = |point: egui::Vec2| {
            let uv = point / dims;
            projection.map_or_else(
                || canvas.min + uv * canvas.size(),
                |projection| projection.project(uv),
            )
        };
        let mut hovered_tip = None;

        for note in &self.notes {
            let screen_pos = screen_point(egui::vec2(note.x, note.y));
            if !room.contains(screen_pos) {
                continue;
            }
            let pin_rect = Rect::from_center_size(screen_pos, egui::vec2(22.0, 22.0));
            let resp = ui.allocate_rect(pin_rect, egui::Sense::click());
            if resp.clicked() {
                clicked_pin = Some(note.id);
            }
            if resp.hovered() {
                hovered_tip = Some((screen_pos, note.clone()));
            }

            let painter = ui.painter().with_clip_rect(room);
            let fill = if note.done {
                Color32::from_rgb(46, 160, 67)
            } else {
                Color32::from_rgb(235, 165, 30)
            };
            if self.selected_note == Some(note.id) {
                painter.circle_stroke(
                    screen_pos,
                    14.0,
                    egui::Stroke::new(2.5_f32, Color32::from_rgb(100, 210, 255)),
                );
            }
            painter.circle_filled(screen_pos, 10.0, fill);
            painter.circle_stroke(
                screen_pos,
                10.0,
                egui::Stroke::new(1.5_f32, Color32::from_black_alpha(200)),
            );
            let label = if note.done {
                "✓".to_string()
            } else {
                note.id.to_string()
            };
            painter.text(
                screen_pos,
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(11.0),
                Color32::WHITE,
            );
        }

        if let Some(id) = clicked_pin {
            self.selected_note = Some(id);
            self.active_note_at = None;
        }

        // Show hover tooltip
        if let Some((pos, note)) = hovered_tip {
            egui::Area::new(egui::Id::new("note_hover_tooltip"))
                .fixed_pos(pos + egui::vec2(12.0, 12.0))
                .order(egui::Order::Tooltip)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_max_width(280.0);
                        ui.horizontal(|ui| {
                            let status = if note.done { "✓ Done" } else { "● Open" };
                            let col = if note.done {
                                Color32::from_rgb(100, 220, 100)
                            } else {
                                Color32::from_rgb(240, 180, 50)
                            };
                            ui.colored_label(col, format!("Note #{} [{status}]", note.id));
                            ui.label(format!("({:.0}, {:.0})", note.x, note.y));
                        });
                        ui.add_space(2.0);
                        ui.label(&note.text);
                        if let Some(diag) = &note.diagnostics {
                            ui.separator();
                            ui.label(format!(
                                "Wet: {:.3} | Dry: {:.3}",
                                diag.wet_total, diag.dry_total
                            ));
                            ui.label(format!("Display: RGB{:?}", diag.display_srgb));
                            ui.label(format!(
                                "Intimate blend: RGB{:?}",
                                diag.optical.intimate_blend_srgb
                            ));
                        }
                    });
                });
        }

        self.note_popover(ui.ctx(), screen_point)
    }

    fn note_popover(
        &mut self,
        ctx: &egui::Context,
        screen_point: impl Fn(egui::Vec2) -> Pos2,
    ) -> Option<Rect> {
        let mut overlay_rect = None;

        // 1. Window for creating a new note at active_note_at
        if let Some(pt) = self.active_note_at {
            let screen_pos = screen_point(pt.to_vec2());
            let popup_id = egui::Id::new("create_note_popup");
            let mut pin_action = false;
            let mut cancel_action = false;

            let window_resp = egui::Window::new("📌 Pin Note for Agent")
                .id(popup_id)
                .fixed_pos(screen_pos + egui::vec2(14.0, 14.0))
                .collapsible(false)
                .resizable(false)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    ui.set_max_width(280.0);
                    ui.label(format!("Canvas coordinate: ({:.0}, {:.0})", pt.x, pt.y));
                    ui.add_space(4.0);
                    let text_resp = ui.add(
                        egui::TextEdit::multiline(&mut self.note_input_text)
                            .hint_text("What looks weird or what should the agent know/do here?")
                            .desired_rows(3),
                    );
                    if self.note_input_text.is_empty() && !text_resp.has_focus() {
                        text_resp.request_focus();
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let can_pin = !self.note_input_text.trim().is_empty()
                            && self.pending_note.is_none()
                            && self.saving_note.is_none();
                        if ui
                            .add_enabled(can_pin, egui::Button::new("📌 Pin & capture"))
                            .clicked()
                        {
                            pin_action = true;
                        }
                        if ui.button("Cancel").clicked() {
                            cancel_action = true;
                        }
                    });
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel_action = true;
                    }
                    if ui.input(|i| {
                        i.key_pressed(egui::Key::Enter) && (i.modifiers.ctrl || i.modifiers.command)
                    }) && !self.note_input_text.trim().is_empty()
                    {
                        pin_action = true;
                    }
                });

            if let Some(w) = window_resp {
                overlay_rect = Some(w.response.rect);
            }

            if pin_action && self.pending_note.is_none() && self.saving_note.is_none() {
                let text = std::mem::take(&mut self.note_input_text);
                self.queue_note(pt, text);
                self.active_note_at = None;
                self.note_tool = false;
            }
            if cancel_action {
                self.active_note_at = None;
                self.note_input_text.clear();
            }
        }

        // 2. Window for viewing/editing selected_note
        if let Some(id) = self.selected_note {
            if let Some(note) = self.notes.iter().find(|n| n.id == id).cloned() {
                let screen_pos = screen_point(egui::vec2(note.x, note.y));
                let popup_id = egui::Id::new("view_note_popup");
                let mut toggle_done = false;
                let mut delete_note = false;
                let mut close_popup = false;

                let window_resp = egui::Window::new(format!("📌 Note #{} Details", note.id))
                    .id(popup_id)
                    .fixed_pos(screen_pos + egui::vec2(14.0, 14.0))
                    .collapsible(false)
                    .resizable(false)
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        ui.set_max_width(340.0);
                        ui.horizontal(|ui| {
                            let status_str = if note.done { "✓ DONE" } else { "● OPEN" };
                            let col = if note.done {
                                Color32::from_rgb(100, 220, 100)
                            } else {
                                Color32::from_rgb(240, 180, 50)
                            };
                            ui.colored_label(col, format!("[{}]", status_str));
                            ui.label(format!(
                                "by {} at ({:.0}, {:.0})",
                                note.author, note.x, note.y
                            ));
                        });
                        ui.add_space(4.0);
                        ui.label(&note.text);

                        if ui.button("Copy note").clicked() {
                            self.copy_note(ctx, &note);
                        }
                        if let Some(capture) = &note.capture {
                            ui.label(format!(
                                "Captured tilt {:+.1}° / {:+.1}°",
                                capture.canvas_tilt_deg[0], capture.canvas_tilt_deg[1]
                            ));
                            if let Some(error) = &capture.screenshot_error {
                                ui.label(format!("Screenshot unavailable: {error}"));
                            }
                            if ui.button("Open evidence folder").clicked() {
                                self.open_note_evidence(&note);
                            }
                        }

                        if let Some(diag) = &note.diagnostics {
                            ui.add_space(6.0);
                            ui.separator();
                            ui.heading("🔬 GPU Layer Diagnostics");
                            ui.label(format!("Wet pigment mass: {:.4}", diag.wet_total));
                            ui.monospace(format!(
                                "  Channels: [{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2}]",
                                diag.wet_channels[0],
                                diag.wet_channels[1],
                                diag.wet_channels[2],
                                diag.wet_channels[3],
                                diag.wet_channels[4],
                                diag.wet_channels[5],
                                diag.wet_channels[6],
                                diag.wet_channels[7],
                            ));
                            ui.label(format!("Dry underlayer mass: {:.4}", diag.dry_total));
                            ui.monospace(format!(
                                "  Channels: [{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2},{:.2}]",
                                diag.dry_channels[0],
                                diag.dry_channels[1],
                                diag.dry_channels[2],
                                diag.dry_channels[3],
                                diag.dry_channels[4],
                                diag.dry_channels[5],
                                diag.dry_channels[6],
                                diag.dry_channels[7],
                            ));
                            ui.add_space(2.0);
                            ui.label(format!("Rendered sRGB: RGB{:?}", diag.display_srgb));
                            ui.label(format!(
                                "Intimate blend sRGB: RGB{:?}",
                                diag.optical.intimate_blend_srgb
                            ));
                            if let Some(ratio) = diag.optical.wet_layer_hiding_ratio_pct {
                                ui.label(format!("Wet layer hiding (black / white Y)  {ratio:.1}%"))
                                    .on_hover_text("Simulated luminance ratio for the same film over ideal black and white grounds. PNG alpha is a separate compositing value.");
                            }
                            ui.label(format!(
                                "R_sub mean: {:.3} | R_int mean: {:.3}",
                                diag.optical.r_sub_mean, diag.optical.r_int_mean
                            ));
                        }

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let done_label = if note.done {
                                "Reopen"
                            } else {
                                "✓ Mark as Done"
                            };
                            if ui.button(done_label).clicked() {
                                toggle_done = true;
                            }
                            if ui.button("🗑 Delete").clicked() {
                                delete_note = true;
                            }
                            if ui.button("Close").clicked() {
                                close_popup = true;
                            }
                        });
                    });

                if let Some(w) = window_resp {
                    overlay_rect = Some(w.response.rect);
                }

                if toggle_done {
                    notes::set_done(&notes::default_path(), note.id, !note.done);
                    self.notes = notes::read(&notes::default_path());
                }
                if delete_note {
                    notes::remove(&notes::default_path(), note.id);
                    self.notes = notes::read(&notes::default_path());
                    self.selected_note = None;
                }
                if close_popup {
                    self.selected_note = None;
                }
            } else {
                self.selected_note = None;
            }
        }

        overlay_rect
    }

    fn notes_manager_ui(&mut self, ctx: &egui::Context) {
        if !self.notes_manager_open {
            return;
        }
        let mut open = self.notes_manager_open;
        let mut pan_to_coord = None;
        let mut inspect_id = None;
        let mut clear_all_done = false;

        let window_resp = egui::Window::new("📋 Notes Manager")
            .id(egui::Id::new("notes_manager_window"))
            .open(&mut open)
            .default_width(380.0)
            .default_height(400.0)
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let total = self.notes.len();
                    let open_n = self.notes.iter().filter(|n| !n.done).count();
                    ui.label(format!("{open_n} open / {total} total"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button("🧹 Clear Done")
                            .on_hover_text("Remove all completed notes")
                            .clicked()
                        {
                            clear_all_done = true;
                        }
                    });
                });
                ui.separator();

                if self.notes.is_empty() {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        ui.label("No pinned notes yet.");
                        ui.label(
                            "Press N or click '📌 Note (N)' and click on the canvas to add one.",
                        );
                    });
                } else {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let mut to_toggle = None;
                        let mut to_delete = None;
                        let mut to_open = None;
                        let mut to_copy = None;

                        for note in &self.notes {
                            ui.group(|ui| {
                                ui.horizontal(|ui| {
                                    let mut done = note.done;
                                    if ui.checkbox(&mut done, "").clicked() {
                                        to_toggle = Some((note.id, done));
                                    }
                                    let badge_col = if note.done {
                                        Color32::from_rgb(46, 160, 67)
                                    } else {
                                        Color32::from_rgb(235, 165, 30)
                                    };
                                    ui.colored_label(badge_col, format!("#{}", note.id));
                                    ui.label(format!("({:.0}, {:.0})", note.x, note.y));

                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .small_button("🗑")
                                                .on_hover_text("Delete note")
                                                .clicked()
                                            {
                                                to_delete = Some(note.id);
                                            }
                                            if ui
                                                .small_button("🔬 Inspect")
                                                .on_hover_text("View GPU layer diagnostics")
                                                .clicked()
                                            {
                                                inspect_id = Some(note.id);
                                            }
                                            if ui
                                                .small_button("🎯 Pan to")
                                                .on_hover_text("Center canvas on this note")
                                                .clicked()
                                            {
                                                pan_to_coord = Some((note.x, note.y));
                                            }
                                        },
                                    );
                                });

                                ui.label(&note.text);

                                ui.horizontal(|ui| {
                                    if ui.small_button("Copy note").clicked() {
                                        to_copy = Some(note.id);
                                    }
                                    if note.capture.is_some()
                                        && ui.small_button("Open evidence folder").clicked()
                                    {
                                        to_open = Some(note.id);
                                    }
                                });

                                if let Some(diag) = &note.diagnostics {
                                    ui.horizontal(|ui| {
                                        ui.monospace(format!(
                                            "Wet: {:.2} | Dry: {:.2} | RGB{:?}",
                                            diag.wet_total, diag.dry_total, diag.display_srgb
                                        ));
                                    });
                                }
                            });
                            ui.add_space(4.0);
                        }

                        if let Some(note) = self
                            .notes
                            .iter()
                            .find(|note| Some(note.id) == to_copy)
                            .cloned()
                        {
                            self.copy_note(ctx, &note);
                        }
                        if let Some(note) = self
                            .notes
                            .iter()
                            .find(|note| Some(note.id) == to_open)
                            .cloned()
                        {
                            self.open_note_evidence(&note);
                        }
                        if let Some((id, done)) = to_toggle {
                            notes::set_done(&notes::default_path(), id, done);
                            self.notes = notes::read(&notes::default_path());
                        }
                        if let Some(id) = to_delete {
                            notes::remove(&notes::default_path(), id);
                            self.notes = notes::read(&notes::default_path());
                            if self.selected_note == Some(id) {
                                self.selected_note = None;
                            }
                        }
                    });
                }
            });

        self.notes_manager_open = open;
        if let Some(w) = window_resp {
            let win_rect = physical_rect(ctx, w.response.rect);
            self.overlay = Some(self.overlay.map_or(win_rect, |o| o.union(win_rect)));
        }

        if clear_all_done {
            notes::clear_done(&notes::default_path());
            self.notes = notes::read(&notes::default_path());
        }
        if let Some((x, y)) = pan_to_coord {
            if let Some(viewport) = self.viewport {
                let rect = self.view.rect(viewport);
                let uv = egui::vec2(
                    x / self.paint.dims.width as f32,
                    y / self.paint.dims.height as f32,
                );
                let current_point = self.canvas_projection.map_or_else(
                    || rect.min + uv * rect.size(),
                    |projection| projection.project(uv),
                );
                let delta = viewport.center() - current_point;
                self.pan_by(delta);
            }
        }
        if let Some(id) = inspect_id {
            self.selected_note = Some(id);
            self.active_note_at = None;
        }
    }

    fn update_rack_sheen(&mut self, pigment: &cabinet::PigmentDef) {
        if let Some(slot) = cabinet::PIGMENTS.iter().position(|p| p.id == pigment.id) {
            let v = self.pigment_sheen.level(pigment).render_values();
            self.paint.rack_sheen[slot] = [v.reflection_strength, v.roughness];
            self.commands.push(Command::EquipRack(slot, pigment.recipe));
        }
    }

    /// Sets a pigment's sheen, or restores the catalog default when `level` is `None`.
    fn apply_pigment_sheen(
        &mut self,
        pigment: &cabinet::PigmentDef,
        level: Option<cabinet::SheenCategory>,
    ) {
        match level {
            Some(level) => self.pigment_sheen.set(pigment, level),
            None => self.pigment_sheen.reset(pigment),
        }
        self.update_rack_sheen(pigment);
        if let Err(error) = self.pigment_sheen.save() {
            self.workbench_status = format!("Could not save pigment sheen: {error}");
        }
    }

    fn sheen_menu_ui(&mut self, ctx: &egui::Context) {
        let Some((pigment, anchor)) = self.sheen_menu else {
            return;
        };
        let current = self.pigment_sheen.level(pigment);
        let edited = self.pigment_sheen.is_overridden(pigment);
        let width = 196.;
        let row = egui::vec2(width, 36.);
        let mut choice = None;
        let mut reset = false;
        let area = egui::Area::new(egui::Id::new("sheen menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2(anchor.right() - width, anchor.bottom() + 2.))
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.weak(format!("{} sheen", pigment.name));
                    for level in cabinet::SheenCategory::ALL {
                        let (rect, response) = ui.allocate_exact_size(row, egui::Sense::click());
                        let selected = level == current;
                        if selected || response.hovered() {
                            let fill = if selected {
                                studio_style::TEAL_FILL
                            } else {
                                ui.visuals().widgets.hovered.weak_bg_fill
                            };
                            ui.painter().rect_filled(rect, 5., fill);
                        }
                        let glyph = Rect::from_center_size(
                            rect.left_center() + egui::vec2(18., 0.),
                            egui::vec2(26., 26.),
                        );
                        paint_sheen_glyph(ui.painter(), glyph, level);
                        ui.painter().text(
                            rect.left_center() + egui::vec2(38., 0.),
                            egui::Align2::LEFT_CENTER,
                            level.label(),
                            egui::FontId::proportional(14.),
                            if selected {
                                studio_style::TEAL
                            } else {
                                studio_style::TEXT
                            },
                        );
                        let values = level.render_values();
                        ui.painter().text(
                            rect.right_center() - egui::vec2(8., 0.),
                            egui::Align2::RIGHT_CENTER,
                            format!(
                                "{:.0}% · {:.2}",
                                values.reflection_strength * 100.,
                                values.roughness
                            ),
                            egui::FontId::proportional(10.),
                            studio_style::MUTED,
                        );
                        if response.clicked() {
                            choice = Some(level);
                        }
                    }
                    if edited {
                        ui.separator();
                        if ui
                            .add_sized(row, egui::Button::new("Reset to default"))
                            .clicked()
                        {
                            reset = true;
                        }
                    }
                });
            });
        let rect = area.response.rect;
        self.overlay = Some(self.overlay.map_or(physical_rect(ctx, rect), |overlay| {
            overlay.union(physical_rect(ctx, rect))
        }));
        if let Some(level) = choice {
            self.apply_pigment_sheen(pigment, Some(level));
            self.sheen_menu = None;
        } else if reset {
            self.apply_pigment_sheen(pigment, None);
            self.sheen_menu = None;
        } else {
            let pressed_outside = ctx.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|at| !rect.contains(at) && !anchor.contains(at))
            });
            if pressed_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.sheen_menu = None;
            }
        }
    }

    fn pigment_info_ui(&mut self, ctx: &egui::Context) {
        let Some(pigment) = self.selected_dossier else {
            return;
        };

        let mut open = true;
        let window = egui::Window::new(pigment.name)
            .id(egui::Id::new("pigment_info"))
            .open(&mut open)
            .anchor(egui::Align2::LEFT_TOP, [12., 48.])
            .default_width(300.)
            .max_width(320.)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("Pigment code: {}", pigment.code));
                ui.label(format!("Opacity: {}", pigment.opacity));
                ui.colored_label(Color32::from_rgb(230, 190, 100), pigment.price_tier);
                ui.separator();
                ui.label(pigment.lore);
            });

        if let Some(window) = window {
            let rect = physical_rect(ctx, window.response.rect);
            self.overlay = Some(self.overlay.map_or(rect, |overlay| overlay.union(rect)));
        }
        if !open {
            self.selected_dossier = None;
        }
    }

    fn guide_ui(&mut self, ctx: &egui::Context) {
        if let Some(index) = self.workbench.guide {
            let entry = &workbench::GUIDE[index];
            let mut open = true;
            let area = egui::Window::new(pigment::NAMES[index])
                .id(egui::Id::new("pigment guide"))
                .open(&mut open)
                .anchor(egui::Align2::LEFT_TOP, [20., 48.])
                .resizable(false)
                .default_width(280.)
                .show(ctx, |ui| {
                    ui.set_max_width(300.);
                    ui.strong(entry.code);
                    ui.label(entry.character);
                    ui.label(entry.use_case);
                    ui.add_space(6.);
                    ui.label(entry.prompt);
                    ui.label("Pigment Studio uses approximate digital paint curves.");
                    ui.hyperlink_to("Manufacturer reference", entry.source);
                    if ui
                        .add_enabled(!self.placement_pending, egui::Button::new("Try this mix"))
                        .clicked()
                    {
                        self.place_tubes(entry.mix);
                        self.workbench.guide = None;
                    }
                });
            if let Some(area) = area {
                let rect = physical_rect(ctx, area.response.rect);
                self.overlay = Some(self.overlay.map_or(rect, |o| o.union(rect)));
            }
            if !open {
                self.workbench.guide = None;
            }
        }
        if self.workbench.exercise {
            let mut open = true;
            let area = egui::Window::new("Get to know your blue").open(&mut open)
                .anchor(egui::Align2::LEFT_TOP, [20., 48.]).resizable(false).default_width(310.)
                .show(ctx, |ui| {
                    ui.set_max_width(320.);
                    ui.label("1. Predict which blue will change the white more.");
                    ui.label("2. Use a clean brush to add equal small amounts of blue to separate dabs of white. Fill a jar with each.");
                    ui.label("3. Adjust the mixes until they look equally light. Compare how much white each needed.");
                    ui.label("4. Repeat one mix with a wiped brush, then with a cleaned brush. Compare the jars.");
                    if ui.add_enabled(!self.placement_pending, egui::Button::new("Set out the four dabs")).clicked() {
                        self.place_tubes([5, 4, 2, 4]);
                    }
                });
            if let Some(area) = area {
                let rect = physical_rect(ctx, area.response.rect);
                self.overlay = Some(self.overlay.map_or(rect, |o| o.union(rect)));
            }
            self.workbench.exercise = open;
        }
        if self.workbench.zorn_exercise {
            let mut open = true;
            let area = egui::Window::new("Get to know your Zorn")
                .open(&mut open)
                .anchor(egui::Align2::LEFT_TOP, [20., 48.])
                .resizable(false)
                .default_width(340.)
                .show(ctx, |ui| {
                    ui.set_max_width(350.);
                    ui.strong("Quit fearing earth tones — work dark-to-light with White:");
                    ui.add_space(4.);
                    ui.label("1. Block in darks & imprimatura first with Burnt Umber + Ivory Black, then hit Dry Canvas (Ctrl+D) to lock the underpainting.");
                    ui.label("2. Mix Yellow Ochre + Venetian Red on the palette, then gradually add Titanium White—the earthy red opens into luminous, lifelike skin tones.");
                    ui.label("3. Use Ivory Black as your 'blue': Ivory Black + Titanium White gives cool slate half-tones; Ivory Black + Yellow Ochre gives muted olive greens.");
                    ui.label("4. Keep shadows thin and transparent; build thick opaque Titanium White mixes in the lit planes.");
                    ui.add_space(4.);
                    if ui
                        .add_enabled(
                            !self.placement_pending,
                            egui::Button::new("Set out the four Zorn dabs"),
                        )
                        .clicked()
                    {
                        // Slots 20..=23: Yellow Ochre, Venetian Red, Titanium White, Ivory Black
                        self.place_tubes([220, 221, 222, 223]);
                    }
                });
            if let Some(area) = area {
                let rect = physical_rect(ctx, area.response.rect);
                self.overlay = Some(self.overlay.map_or(rect, |o| o.union(rect)));
            }
            self.workbench.zorn_exercise = open;
        }
    }
    fn draw_dry_notice(&self, ui: &egui::Ui, room: Rect, canvas: Rect) {
        let painter = ui.painter().with_clip_rect(room);
        let text = painter.layout_no_wrap(
            "Canvas dry · Ready to glaze".into(),
            egui::TextStyle::Body.resolve(ui.style()),
            studio_style::TEXT,
        );
        let padding = egui::vec2(10., 5.);
        let size = text.size() + padding * 2.;
        let visible = canvas.intersect(room);
        let x = (visible.center().x - size.x * 0.5)
            .clamp(room.left(), (room.right() - size.x).max(room.left()));
        let y = (visible.bottom() + 8.).min(room.bottom() - size.y - 8.);
        let pill = Rect::from_min_size(egui::pos2(x, y.max(room.top())), size);
        painter.rect(
            pill,
            5.,
            studio_style::PANEL,
            egui::Stroke::new(1., studio_style::BRONZE),
            egui::StrokeKind::Inside,
        );
        painter.galley(pill.min + padding, text, studio_style::TEXT);
    }

    fn queue_note(&mut self, point: Pos2, text: String) {
        if self.pending_note.is_none() && self.saving_note.is_none() {
            self.pending_note = Some((point, text));
            self.workbench_status = "Capturing note evidence…".into();
            self.window.request_redraw();
        }
    }

    fn note_capture_context(&self, point: Pos2) -> notes::NoteCapture {
        let (tool, brush_size_px) = if self.paint.layers.active == gpu::ActiveLayer::Sketch {
            (
                if self.charcoal_erase {
                    "Eraser"
                } else {
                    "Charcoal"
                }
                .to_string(),
                self.charcoal_size,
            )
        } else if self.splatter_selected {
            ("Splatter".into(), self.splatter.droplet_size)
        } else if self.ink_selected {
            ("Ink".into(), Dab::ink_radius(self.pressure) * 2.0)
        } else {
            (
                format!("{:?}", self.brush),
                self.workbench.sizes[self.brush.size_index()],
            )
        };
        let pin_window_px = self.canvas.map(|rect| {
            let uv = point.to_vec2()
                / egui::vec2(self.paint.dims.width as f32, self.paint.dims.height as f32);
            let pixel = self.canvas_projection.map_or_else(
                || rect.min + uv * rect.size(),
                |projection| projection.project(uv),
            );
            [pixel.x, pixel.y]
        });
        notes::NoteCapture {
            version: 1,
            app_version: env!("CARGO_PKG_VERSION").into(),
            gpu: self.adapter_info.name.clone(),
            gpu_driver: self.adapter_info.driver_info.clone(),
            project_name: self
                .current_project
                .as_ref()
                .and_then(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned()),
            canvas_size: [self.paint.dims.width, self.paint.dims.height],
            canvas_tilt_deg: [self.paint.canvas_tilt.x, self.paint.canvas_tilt.y],
            pin_window_px,
            lighting: self.paint.lighting.into(),
            neural_gloss: self.paint.neural_gloss,
            reflection_only: self.paint.reflection_only,
            seamless_tiling: self.paint.tile,
            layers: self.paint.layers.into(),
            tool,
            brush_size_px,
            gravity: self.gravity,
            zoom: self.view.zoom,
            display_scale: self.egui_state.egui_ctx().pixels_per_point(),
            recording_event_count: self.recording.events.len(),
            screenshot: None,
            screenshot_error: None,
            diagnostics_error: None,
            evidence_folder: None,
        }
    }

    fn poll_note_capture(&mut self) {
        let Some(pending) = &self.saving_note else {
            return;
        };
        let _ = self.device.poll(wgpu::Maintain::Poll);
        let result = match pending.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("The capture worker stopped.".into())
            }
        };
        self.saving_note = None;
        self.workbench_status = match result {
            Ok(note) => {
                self.notes = notes::read(&notes::default_path());
                audio::play(audio::Sound::BrassClick);
                if note
                    .capture
                    .as_ref()
                    .is_some_and(|capture| capture.screenshot.is_some())
                {
                    format!("Pinned note #{} with a canvas screenshot.", note.id)
                } else {
                    format!("Pinned note #{}. Screenshot unavailable.", note.id)
                }
            }
            Err(error) => format!("Could not save note: {error}"),
        };
        self.window.request_redraw();
    }

    fn copy_note(&mut self, _ctx: &egui::Context, note: &notes::Note) {
        let result = notes::clipboard_text(note)
            .map_err(|error| error.to_string())
            .and_then(|report| {
                #[cfg(windows)]
                return clipboard_win::set_clipboard_string(&report)
                    .map_err(|error| error.to_string());
                #[cfg(not(windows))]
                {
                    _ctx.copy_text(report);
                    Ok(())
                }
            });
        self.workbench_status = match result {
            Ok(()) => format!("Copied note #{}.", note.id),
            Err(error) => format!("Could not copy note: {error}"),
        };
    }

    fn open_note_evidence(&mut self, note: &notes::Note) {
        let result = notes::evidence_folder(note)
            .ok_or_else(|| "Evidence folder not found.".to_string())
            .and_then(|path| {
                std::process::Command::new("explorer.exe")
                    .arg(path)
                    .spawn()
                    .map_err(|err| err.to_string())
            });
        if let Err(error) = result {
            self.workbench_status = error;
        }
    }

    fn redraw(&mut self, measure: bool) -> Result<Option<benchmark::FrameTiming>, String> {
        if !self.drawable {
            return Ok(None);
        }
        let started = Instant::now();
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.surface_config);
                self.window.request_redraw();
                return Ok(None);
            }
            Err(wgpu::SurfaceError::Timeout) => {
                self.window.request_redraw();
                return Ok(None);
            }
            Err(error) => return Err(format!("The GPU stopped presenting the canvas. Reopen the app and check your graphics driver. {error}")),
        };
        let looks =
            matches!(&self.export_path, Some(path) if !matches!(path, PendingExport::Project(_)));
        if looks
            || self.pending_texture_set.is_some()
            || self.pending_note.is_some()
            || self.show_gif_export
        {
            // These show the frame on the easel.
            self.stop_film();
        }
        self.run_plate_request();
        self.step_in_betweens();
        let had_paint_work =
            self.commands.iter().any(|c| matches!(c, Command::Dab(_))) || self.gravity.enabled;
        let acquired = Instant::now();
        // Capture one frame after the pin dialog closes so it cannot obscure the evidence.
        let note_request = self.pending_note.take();
        let ctx = self.egui_state.egui_ctx().clone();
        let input = self.egui_state.take_egui_input(&self.window);
        let output = ctx.run(input, |ctx| self.layout(ctx));
        self.pen.update_windows(&ctx);
        if std::mem::take(&mut self.pen_waits_for_ui) && self.drain_pen() {
            self.window.request_redraw();
        }
        let repaint_delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |viewport| viewport.repaint_delay);
        // Egui answers `Duration::MAX` when it can wait for input, which has no deadline.
        self.repaint_at = Instant::now().checked_add(repaint_delay);
        let paint_pointer = output.platform_output.cursor_icon == egui::CursorIcon::Crosshair;
        self.egui_state
            .handle_platform_output(&self.window, output.platform_output);
        if paint_pointer {
            if let Some(cursor) = &self.paint_cursor {
                self.window.set_cursor(cursor.clone());
            }
        }
        self.window
            .set_cursor_visible(!(paint_pointer && self.stroke.is_some()));
        let jobs = ctx.tessellate(output.shapes, output.pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.surface_config.width, self.surface_config.height],
            pixels_per_point: output.pixels_per_point,
        };
        for (id, delta) in &output.textures_delta.set {
            self.renderer
                .update_texture(&self.device, &self.queue, *id, delta);
        }
        self.advance_move();
        for _ in 0..14 {
            let Some(cmd) = self.replay_queue.pop_front() else {
                break;
            };
            self.commands.push(cmd);
        }
        if !self.replay_queue.is_empty() {
            self.window.request_redraw();
        }
        if self.commands.is_empty() {
            if let Some((dir, options)) = self.pending_texture_set.take() {
                self.status = match texture_set::export_texture_set(
                    &self.device,
                    &self.queue,
                    (self.plates).show_now(&self.device, &self.queue, &mut self.paint),
                    &dir,
                    &options,
                ) {
                    Ok(_) => format!("Exported texture set to {}", dir.display()),
                    Err(err) => format!("Texture set export failed: {err}"),
                };
                self.window.request_redraw();
            }
        } else if self.pending_texture_set.is_some() {
            self.window.request_redraw();
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let limit = if self.pending_agent.is_some() {
            64
        } else {
            MAX_COMMANDS
        };
        let count = self.commands.len().min(limit);
        let checked_palette = self.commands[..count]
            .iter()
            .any(|command| matches!(command, Command::CheckTubes(_)));
        self.paint.encode(
            &self.device,
            &self.queue,
            &mut encoder,
            &self.commands[..count],
        );
        self.refresh_plates(&mut encoder);
        if self.show_gif_export {
            self.gif_preview.render(
                self.plates.shown(&mut self.paint),
                &self.queue,
                &mut encoder,
                self.gif_options,
            );
        }
        let load_readback = (count > 0
            && self.load_readback.is_none()
            && self.last_load_readback.elapsed() >= Duration::from_millis(100))
        .then(|| self.paint.readback_brush_state(&self.device, &mut encoder));
        if self.commands[..count].iter().any(Command::changes_document) {
            self.document.changed();
        }
        self.commands.drain(..count);
        if count > 0 && self.commands.is_empty() && self.undo_marks.len() == self.gpu_undo_depth {
            for _ in 0..self.paint.trim_history(768 << 20) {
                if self.undo_marks.is_empty() {
                    break;
                }
                self.undo_marks.remove(0);
                self.workbench.history.pop_front();
                self.gpu_undo_depth -= 1;
            }
        }
        if count > 0 && self.commands.is_empty() && self.stroke.is_none() {
            // Some buttons wait for paint work, and this frame's layout still saw it.
            self.window.request_redraw();
        }
        if self.loading_uhd_demo && self.replay_queue.is_empty() && self.commands.is_empty() {
            self.loading_uhd_demo = false;
            self.mark_document_clean();
            self.status =
                "Loaded 4K UHD Mixing Matrix (3840×2160) — try Splatter → Matrix Plow!".into();
            self.window.request_redraw();
        }
        let agent_readback = (self.pending_agent.is_some()
            && self.agent_readback.is_none()
            && self.commands.is_empty())
        .then(|| self.paint.readback_brush_state(&self.device, &mut encoder));
        if self.restoring_undo && self.commands.is_empty() {
            self.reset_pen();
            self.restoring_undo = false;
            self.window.request_redraw();
        }
        let placement =
            checked_palette.then(|| self.paint.placement_readback(&self.device, &mut encoder));
        // The sample waits for the paint that is still on its way.
        let jar_sample = self
            .jar_sample
            .filter(|_| self.commands.is_empty() && self.placement_result.is_none())
            .map(|(surface, point)| {
                self.paint
                    .swatch_readback(&self.device, &mut encoder, surface, point)
            });
        let export = if self.commands.is_empty() && self.replay_queue.is_empty() {
            self.export_path.take().map(|pending| match pending {
                PendingExport::Image(path, kind) => {
                    let buffer = self.plates.shown(&mut self.paint).readback_kind(
                        &self.device,
                        &self.queue,
                        &mut encoder,
                        kind,
                    );
                    PendingReadback::Image(path, buffer, kind.is_srgb())
                }
                PendingExport::Gif(path, options) => {
                    let settings = gif_export::Settings::new(&self.paint, options);
                    let buffers = self.plates.shown(&mut self.paint).readback_gif_frames(
                        &self.device,
                        &self.queue,
                        &mut encoder,
                        &settings,
                    );
                    PendingReadback::Gif(path, settings, buffers)
                }
                PendingExport::Html(path) => {
                    let view = html_viewer::View::new(&path, &self.paint);
                    let buffers = self.plates.shown(&mut self.paint).readback_viewer_maps(
                        &self.device,
                        &self.queue,
                        &mut encoder,
                    );
                    PendingReadback::Html(path, view, buffers)
                }
                PendingExport::Palette(path) => {
                    let buffer = self.paint.readback_custom_jars(&self.device, &mut encoder);
                    PendingReadback::Palette(path, buffer, self.workbench.session.jars)
                }
                PendingExport::Project(path) => {
                    let mut meta = self.project_meta();
                    let (plates, parts) = self.plates.save(&self.paint).unzip();
                    meta.plates = plates;
                    let paint = gpu::ProjectPaint::new(
                        &self.paint,
                        parts.unwrap_or_default(),
                        &self.device,
                        &self.queue,
                        &mut encoder,
                        gpu::PLATE_READBACK,
                    );
                    PendingReadback::Project(path, meta, paint)
                }
            })
        } else {
            self.window.request_redraw();
            None
        };
        let extra =
            self.renderer
                .update_buffers(&self.device, &self.queue, &mut encoder, &jobs, &screen);
        {
            let view = frame.texture.create_view(&Default::default());
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            self.renderer
                .render(&mut pass.forget_lifetime(), &jobs, &screen);
        }
        let note_readback = note_request.and_then(|(point, text)| {
            if !self.commands.is_empty() || !self.replay_queue.is_empty() {
                self.pending_note = Some((point, text));
                self.window.request_redraw();
                return None;
            }
            let diagnostics = self.paint.encode_diagnostics(
                &self.device,
                &mut encoder,
                point.x as u32,
                point.y as u32,
            );
            let screenshot = self
                .viewport
                .ok_or_else(|| "The canvas viewport is unavailable.".to_string())
                .and_then(|rect| {
                    notes::encode_screenshot(&self.device, &mut encoder, &frame.texture, rect)
                });
            Some((
                point,
                text,
                self.note_capture_context(point),
                diagnostics,
                screenshot,
            ))
        });
        let encoded = Instant::now();
        let submission = self
            .queue
            .submit(extra.into_iter().chain([encoder.finish()]));
        if let Some(buffer) = load_readback {
            self.last_load_readback = Instant::now();
            self.load_readback = Some(PaintGpu::map_bytes_async(buffer));
            self.window.request_redraw();
        }
        if let Some(buffer) = agent_readback {
            self.agent_readback = Some(PaintGpu::map_bytes_async(buffer));
        }
        if let Some((point, text, capture, diagnostics, screenshot)) = note_readback {
            self.saving_note = Some(notes::save_capture(
                notes::default_path(),
                point,
                text,
                capture,
                diagnostics,
                screenshot,
            ));
        }
        if let Some(buffer) = placement {
            self.placement_result = Some(gpu::read_answer(buffer, |bytes| bytes[0] != 0));
        }
        if let Some(buffer) = jar_sample {
            self.placement_result = Some(gpu::read_answer(buffer, gpu::holds_paint));
        }
        if let Some(readback) = export {
            self.exporting_project = matches!(&readback, PendingReadback::Project(..))
                .then(|| self.document.stamp(self.document_appearance()));
            self.exporting = Some(match readback {
                PendingReadback::Image(path, buffer, is_srgb) => {
                    gpu::export_sized(buffer, self.paint.dims, path, is_srgb)
                }
                PendingReadback::Gif(path, settings, buffers) => {
                    gif_export::save_async(path, settings, buffers)
                }
                PendingReadback::Html(path, view, buffers) => {
                    html_viewer::save_async(path, view, buffers)
                }
                PendingReadback::Palette(path, buffer, jars) => {
                    gpu::export_palette(buffer, jars, path)
                }
                PendingReadback::Project(path, meta, Ok(paint)) => {
                    gpu::save_project(paint, meta, path)
                }
                PendingReadback::Project(_, _, Err(error)) => {
                    let (failed, result) = std::sync::mpsc::channel();
                    let _ = failed.send(Err(error));
                    result
                }
            });
            self.window.request_redraw();
        }
        self.window.pre_present_notify();
        let present_started = Instant::now();
        frame.present();
        if let Some(updates) = &mut self.updates {
            updates.frame_presented();
        }
        let presented = Instant::now();
        if measure {
            let _ = self
                .device
                .poll(wgpu::Maintain::WaitForSubmissionIndex(submission));
        }
        if had_paint_work {
            let ms = started.elapsed().as_secs_f32() * 1000.0;
            self.paint_ms_ema = self.paint_ms_ema * 0.85 + ms * 0.15;
        }
        for id in &output.textures_delta.free {
            self.renderer.free_texture(id);
        }
        Ok(measure.then(|| benchmark::FrameTiming {
            total: started.elapsed(),
            acquire: acquired - started,
            encode: encoded - acquired,
            present: presented - present_started,
            gpu_and_submit: (present_started - encoded) + presented.elapsed(),
        }))
    }
}

fn light_pad(ui: &mut egui::Ui, light: &mut gpu::Lighting) {
    const RADIUS: f32 = 30.0;
    ui.label("Light");
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(72.0), egui::Sense::click_and_drag());
    let center = rect.center();
    if response.clicked() || response.dragged() {
        response.request_focus();
        if let Some(pos) = response.interact_pointer_pos() {
            let delta = pos - center;
            if delta.length() > 0.5 {
                light.light_angle_deg = delta.x.atan2(-delta.y).to_degrees().rem_euclid(360.0);
            }
            light.light_elevation_deg = 75.0 - 60.0 * (delta.length() / RADIUS).min(1.0);
            light.enabled = true;
        }
    }
    let painter = ui.painter();
    let stroke = egui::Stroke::new(1.0, studio_style::BRONZE);
    painter.circle_stroke(center, RADIUS, stroke);
    painter.circle_stroke(center, RADIUS * 0.5, stroke);
    let (sin, cos) = light.light_angle_deg.to_radians().sin_cos();
    let point =
        center + egui::vec2(sin, -cos) * RADIUS * ((75.0 - light.light_elevation_deg) / 60.0);
    painter.line_segment([center, point], stroke);
    painter.circle_filled(
        point,
        5.0,
        if light.enabled {
            Color32::from_rgb(255, 211, 117)
        } else {
            Color32::GRAY
        },
    );
    response.on_hover_text("Drag around to aim the light. Center raises it, rim lowers it. Dragging turns lighting on.");
    if ui.button("Reset light").clicked() {
        let default = gpu::Lighting::default();
        light.light_angle_deg = default.light_angle_deg;
        light.light_elevation_deg = default.light_elevation_deg;
        light.enabled = true;
    }
    ui.label(format!(
        "{:.0}° / {:.0}°",
        light.light_angle_deg, light.light_elevation_deg
    ));
}

fn canvas_tilt_control(ui: &mut egui::Ui, tilt: &mut egui::Vec2) {
    const LIMIT: f32 = 45.0;
    const RADIUS: f32 = 30.0;
    ui.label("Canvas tilt");
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(72.0), egui::Sense::click_and_drag());
    let center = rect.center();
    if response.clicked() || response.dragged() {
        response.request_focus();
        if let Some(pointer) = response.interact_pointer_pos() {
            *tilt = ((pointer - center) * (LIMIT / RADIUS))
                .clamp(-egui::Vec2::splat(LIMIT), egui::Vec2::splat(LIMIT));
        }
    }
    if response.has_focus() {
        let keyboard = ui.input_mut(|input| {
            let mut offset = egui::Vec2::ZERO;
            for (key, axis) in [
                (egui::Key::ArrowLeft, -egui::Vec2::X),
                (egui::Key::ArrowRight, egui::Vec2::X),
                (egui::Key::ArrowUp, -egui::Vec2::Y),
                (egui::Key::ArrowDown, egui::Vec2::Y),
            ] {
                if input.consume_key(egui::Modifiers::NONE, key) {
                    offset += axis * 3.0;
                }
            }
            offset
        });
        *tilt = (*tilt + keyboard).clamp(-egui::Vec2::splat(LIMIT), egui::Vec2::splat(LIMIT));
    }
    let painter = ui.painter();
    let stroke = egui::Stroke::new(1.0, studio_style::BRONZE);
    painter.rect_stroke(rect, 5.0, stroke, egui::StrokeKind::Inside);
    for axis in [egui::Vec2::X, egui::Vec2::Y] {
        painter.arrow(center, axis * RADIUS, stroke);
        painter.arrow(center, -axis * RADIUS, stroke);
    }
    painter.circle_filled(center + *tilt * (RADIUS / LIMIT), 4.5, Color32::LIGHT_GRAY);
    response.on_hover_text("Drag to tilt the canvas under the studio light.");
    if ui.button("Reset tilt").clicked() {
        *tilt = egui::Vec2::ZERO;
    }
    if *tilt != egui::Vec2::ZERO {
        ui.label(format!("{:+.0}° / {:+.0}°", tilt.x, tilt.y));
    }
}

#[derive(Clone, Copy)]
struct CanvasProjection {
    rect: Rect,
    right: egui::Vec2,
    down: egui::Vec2,
    depth: egui::Vec2,
}

impl CanvasProjection {
    fn tilted(rect: Rect, tilt: egui::Vec2) -> Option<Self> {
        if tilt == egui::Vec2::ZERO || !rect.is_positive() {
            return None;
        }
        let [right, down, _] = gpu::canvas_tilt_basis(tilt);
        let distance = 1.6 * rect.size().max_elem().max(1.0);
        Some(Self {
            rect,
            right: egui::vec2(right[0], right[1]),
            down: egui::vec2(down[0], down[1]),
            depth: egui::vec2(right[2], down[2]) / distance,
        })
    }

    fn project(self, uv: egui::Vec2) -> Pos2 {
        let local = (uv - egui::Vec2::splat(0.5)) * self.rect.size();
        let scale = 1.0 / (1.0 - self.depth.dot(local));
        self.rect.center() + (self.right * local.x + self.down * local.y) * scale
    }

    fn unproject(self, position: Pos2) -> Option<egui::Vec2> {
        let offset = position - self.rect.center();
        // Move the perspective denominator to the other side and solve for local X/Y.
        let right = self.right + offset * self.depth.x;
        let down = self.down + offset * self.depth.y;
        let determinant = right.x * down.y - right.y * down.x;
        if determinant <= f32::EPSILON {
            return None;
        }
        let local = egui::vec2(
            offset.x * down.y - offset.y * down.x,
            right.x * offset.y - right.y * offset.x,
        ) / determinant;
        Some(local / self.rect.size() + egui::Vec2::splat(0.5))
    }

    fn corners(self) -> [Pos2; 4] {
        [
            egui::Vec2::ZERO,
            egui::Vec2::X,
            egui::Vec2::splat(1.0),
            egui::Vec2::Y,
        ]
        .map(|uv| self.project(uv))
    }

    fn bounds(self) -> Rect {
        Rect::from_points(&self.corners())
    }
}

fn paint_tilted_canvas(
    painter: &egui::Painter,
    texture: egui::TextureId,
    uv: Rect,
    projection: CanvasProjection,
    border: bool,
) {
    const STEPS: u32 = 12;
    let mut mesh = egui::Mesh::with_texture(texture);
    for row in 0..=STEPS {
        for col in 0..=STEPS {
            let u = col as f32 / STEPS as f32;
            let v = row as f32 / STEPS as f32;
            let index = row * (STEPS + 1) + col;
            mesh.vertices.push(egui::epaint::Vertex {
                pos: projection.project(egui::vec2(u, v)),
                uv: uv.min + egui::vec2(u * uv.width(), v * uv.height()),
                color: Color32::WHITE,
            });
            if row < STEPS && col < STEPS {
                mesh.add_triangle(index, index + 1, index + STEPS + 1);
                mesh.add_triangle(index + 1, index + STEPS + 2, index + STEPS + 1);
            }
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    if !border {
        return;
    }
    painter.add(egui::Shape::closed_line(
        projection.corners().to_vec(),
        egui::Stroke::new(1.0, studio_style::BRONZE),
    ));
}

fn workbench_width(available_width: f32) -> f32 {
    if available_width >= 1_180. {
        (available_width * 0.44).clamp(515., 610.)
    } else {
        (available_width * 0.37).clamp(235., 365.)
    }
}

/// Draws a small sphere whose highlight grows with the gloss level.
fn paint_sheen_glyph(painter: &egui::Painter, rect: Rect, level: cabinet::SheenCategory) {
    let index = cabinet::SheenCategory::ALL
        .iter()
        .position(|&l| l == level)
        .unwrap_or(0) as f32;
    let center = rect.center();
    let radius = rect.width().min(rect.height()) * 0.36;
    painter.circle_filled(center, radius, Color32::from_rgb(52, 56, 62));
    painter.circle_stroke(center, radius, egui::Stroke::new(1., studio_style::BRONZE));
    let spot = center + egui::vec2(-radius * 0.34, -radius * 0.34);
    let alpha = (70. + index * 36.) as u8;
    painter.circle_filled(spot, 0.9 + index * 0.75, Color32::from_white_alpha(alpha));
}

fn paint_sheen_chip(
    ui: &egui::Ui,
    rect: Rect,
    level: cabinet::SheenCategory,
    edited: bool,
    active: bool,
) {
    let fill = if active {
        studio_style::TEAL_FILL
    } else {
        ui.visuals().widgets.inactive.weak_bg_fill
    };
    ui.painter().rect_filled(rect.shrink(1.), 5., fill);
    paint_sheen_glyph(ui.painter(), rect, level);
    if edited {
        ui.painter().circle_filled(
            rect.right_top() + egui::vec2(-6., 6.),
            2.5,
            studio_style::TEAL,
        );
    }
}

fn physical_rect(ctx: &egui::Context, rect: Rect) -> Rect {
    let scale = ctx.pixels_per_point();
    Rect::from_min_max(
        (rect.min.to_vec2() * scale).to_pos2(),
        (rect.max.to_vec2() * scale).to_pos2(),
    )
}

struct CanvasView {
    zoom: f32,
    pan: egui::Vec2,
    aspect: f32,
}

impl Default for CanvasView {
    fn default() -> Self {
        Self {
            zoom: 1.,
            pan: egui::Vec2::ZERO,
            aspect: 1.,
        }
    }
}

impl CanvasView {
    fn fit(viewport: Rect) -> f32 {
        (viewport.width().min(viewport.height()) - 32.).max(1.)
    }

    fn fit_size(&self, viewport: Rect) -> egui::Vec2 {
        let max_w = (viewport.width() - 32.).max(1.);
        let max_h = (viewport.height() - 32.).max(1.);
        let aspect = self.aspect.max(0.1);
        if max_w / max_h > aspect {
            egui::vec2(max_h * aspect, max_h)
        } else {
            egui::vec2(max_w, max_w / aspect)
        }
    }

    fn rect(&self, viewport: Rect) -> Rect {
        let fit = Self::fit(viewport);
        Rect::from_center_size(
            viewport.center() + self.pan * fit,
            self.fit_size(viewport) * self.zoom,
        )
    }

    fn pan_by(&mut self, viewport: Rect, delta: egui::Vec2) {
        let fit = Self::fit(viewport);
        self.pan += delta / fit;
        let limit = (viewport.size() * 0.5 - egui::Vec2::splat(24.)) / fit
            + egui::Vec2::splat(self.zoom * 0.5);
        let limit = limit.max(egui::Vec2::ZERO);
        self.pan = self.pan.clamp(-limit, limit);
    }

    fn zoom_at(&mut self, viewport: Rect, cursor: Pos2, steps: f32) {
        let zoom = (self.zoom * 1.18_f32.powf(steps)).clamp(0.25, 16.);
        let before = self.rect(viewport).center();
        let after = cursor + (before - cursor) * (zoom / self.zoom);
        self.zoom = zoom;
        self.pan_by(viewport, after - before);
    }
}
