use std::{fs, path::Path, process::ExitCode};

use serde_json::{json, Value};

use crate::{
    cabinet::{PigmentGroup, PIGMENTS},
    color_mix,
    gpu::ExportKind,
    recording,
    workflows::WORKFLOWS,
};

const HELP: &str = r#"Pigment Studio

Run without arguments to open the desktop workbench.

Agent and painting commands
  --help, -h                         Show this help without starting Direct3D.
  guide [list | FILE.md]              Print the painting guide, list topics or read one.
  mix <#rrggbb>...                    Find pigment recipes for screen colors.
  capabilities --json                 Print tool examples, pigments, and recording schema.
  workflows list [--json]             List built-in painting workflows.
  workflows describe <id> [--json]    Show a workflow and its review checkpoints.
  live --session <address/token>      Send JSON lines to a workbench attachment.
  open <file.pigment|reference.png>   Open the file in a new workbench window.
  skill install [--replace]           Add the /pigment painting skill to Claude Code.
  example stroke --out <new-folder>   Mix paint, render a stroke, and save its recording.
  --serve                             Keep one DX12 session open over stdin/stdout.
  --render <recording.json> --out <image.png|project.pigment>
                                      Replay recorded brushstrokes. PNG modes include
                                      color, transparent, albedo, height, normal,
                                      roughness, and specular.
  --texture-set <recording.json> --out <folder> --profile <engine>
                                      Write an engine-ready PBR texture set and manifest
                                      (unreal, godot, threejs, blender, unity-urp, unity-hdrp).
  --production <queue.json>           Render independent PNGs with persistent Windows workers.
  --production-status <queue.json>    Read progress, resource usage and receipts.
  --production-pause <queue.json>     Pause after the current jobs finish.
  --production-resume <queue.json>    Clear the pause flag for a running queue.
  --batch <manifest.json>             Replay multiple render jobs on one DX12 device.
  --compare-brushes <manifest.json> <new-folder>
                                      Export matched before/after crops from a wet base.
  --export-palette <palette.json|palette.gpl>
                                      Export the built-in pigment palette.
  --replay <recording.json>           Open the workbench with a recording.
  --benchmark                         Measure the desktop's 120 Hz input path.
  --benchmark-plates <count>          Paint over this many glass plates in the benchmark.

Start here
  pigment-studio-ink.exe example stroke --out first-stroke

No repository is required. To paint any subject, read the output of guide. For an interactive headless session, start --serve,
send one JSON object per line, and read one response per line. See
capabilities --json for a complete mix-and-stroke request and render request.
"#;

const GUIDE: &str = include_str!("../docs/PAINTING_GUIDE.md");

const EXAMPLE: &str = r#"{
  "format": "pigment-studio-recording-v3",
  "canvas_width": 512,
  "canvas_height": 256,
  "events": [
    {
      "type": "set_mix",
      "material": "satin",
      "brush": "round",
      "recipe": [0.36, 0.04, 0, 0.60, 0, 0, 0, 0],
      "clean": true
    },
    {
      "type": "stroke",
      "id": "first-stroke",
      "group": "example",
      "surface": "canvas",
      "brush": "round",
      "diameter": 66,
      "round_pressure": true,
      "samples": [
        {"x": 72, "y": 179, "pressure": 0.28, "timestamp_ms": 0},
        {"x": 141, "y": 141, "pressure": 0.66, "timestamp_ms": 16},
        {"x": 217, "y": 129, "pressure": 0.86, "timestamp_ms": 32},
        {"x": 297, "y": 146, "pressure": 0.76, "timestamp_ms": 48},
        {"x": 382, "y": 134, "pressure": 0.54, "timestamp_ms": 64},
        {"x": 441, "y": 91, "pressure": 0.19, "timestamp_ms": 80}
      ]
    }
  ]
}
"#;

pub fn handles(args: &[String]) -> bool {
    matches!(
        args.first().map(String::as_str),
        Some(
            "--help"
                | "-h"
                | "help"
                | "capabilities"
                | "example"
                | "guide"
                | "live"
                | "mix"
                | "open"
                | "skill"
                | "workflows"
        )
    )
}

pub fn run(args: &[String]) -> ExitCode {
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["--help" | "-h" | "help"] => print!("{HELP}"),
        ["guide"] => print!("{GUIDE}"),
        ["guide", "list"] => {
            for (name, _) in crate::agent_skill::guides() {
                println!("{name}");
            }
        }
        ["guide", topic] => {
            let Some((_, text)) =
                crate::agent_skill::guides().find(|(name, _)| name.eq_ignore_ascii_case(topic))
            else {
                eprintln!("Unknown guide {topic}. Run guide list for available topics.");
                return ExitCode::FAILURE;
            };
            print!("{text}");
        }
        ["mix", colors @ ..] if !colors.is_empty() => {
            match colors
                .iter()
                .map(|text| color_mix::parse_hex(text))
                .collect()
            {
                Ok(targets) => {
                    let targets: Vec<_> = targets;
                    for target in targets {
                        println!("{}", color_mix::report(target));
                    }
                }
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::FAILURE;
                }
            }
        }
        ["capabilities", "--json"] => println!("{}", capabilities()),
        ["open", path] => {
            if let Err(err) = crate::open_file(Path::new(path)) {
                eprintln!("Open failed: {err}");
                return ExitCode::FAILURE;
            }
        }
        ["skill", "install", replace @ ..] if matches!(replace, [] | ["--replace"]) => {
            match crate::agent_skill::install_command(!replace.is_empty()) {
                Ok(message) => println!("{message}"),
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::FAILURE;
                }
            }
        }
        ["live", "--session", session] => {
            if let Err(err) = crate::live_agent::run_client(session) {
                eprintln!("Live attachment failed: {err}");
                return ExitCode::FAILURE;
            }
        }
        ["workflows", "list" | "describe", ..] => {
            if let Err(err) = workflows_command(args) {
                eprintln!("{err}");
                return ExitCode::FAILURE;
            }
        }
        ["example", "stroke", "--out", output] if !output.is_empty() => {
            match render_example(Path::new(output)) {
                Ok(result) => println!("{result}"),
                Err(err) => {
                    eprintln!("Stroke example failed: {err}");
                    return ExitCode::FAILURE;
                }
            }
        }
        [command, ..] => {
            let usage = match *command {
                "capabilities" => "capabilities --json",
                "guide" => "guide",
                "mix" => "mix <#rrggbb>...",
                "example" => "example stroke --out <new-folder>",
                "workflows" => "workflows list [--json] | workflows describe <id> [--json]",
                "live" => "live --session <address/token>",
                "open" => "open <file.pigment|reference.png>",
                "skill" => "skill install [--replace]",
                _ => "--help",
            };
            eprintln!("Usage: pigment-studio-ink.exe {usage}");
            return ExitCode::FAILURE;
        }
        [] => unreachable!("CLI dispatch requires a command"),
    }
    ExitCode::SUCCESS
}

fn workflows_command(args: &[String]) -> Result<(), String> {
    let json_output = args.last().is_some_and(|arg| arg == "--json");
    let args = if json_output {
        &args[..args.len() - 1]
    } else {
        args
    };
    match args {
        [_, action] if action == "list" => {
            if json_output {
                println!("{}", workflow_index());
            } else {
                for workflow in WORKFLOWS {
                    println!("{}  {}", workflow.id, workflow.title);
                }
            }
        }
        [_, action, id] if action == "describe" => {
            let workflow = WORKFLOWS
                .iter()
                .find(|workflow| workflow.id == id)
                .ok_or_else(|| {
                    format!(
                        "Unknown workflow '{id}'. Run workflows list to see available workflows."
                    )
                })?;
            if json_output {
                println!(
                    "{}",
                    json!({"format": "pigment-studio-workflow-v1", "workflow": workflow})
                );
            } else {
                workflow.print();
            }
        }
        _ => {
            return Err("Usage: workflows list [--json] | workflows describe <id> [--json]".into())
        }
    }
    Ok(())
}

fn glass_plates() -> Value {
    json!({
        "add": "add_plate lays clear glass over the active plate and makes it active. All painting and stroke operations work on the active plate. select_plate changes it.",
        "change": "change_plate sets name, visible, offset in whole pixels from where the plate was painted, or above (the id of the plate to lie on). The board stays at the back.",
        "undo": "delete_plate can be taken back with restore_plate until the next deletion.",
        "behavior": "Each plate has its own palette, brushes, recording and undo. Wet paint never mixes between plates, and thin paint tints what lies behind it. capture and render show all visible plates.",
        "example_requests": [
            {"op": "add_plate", "name": "Fish"},
            {"op": "change_plate", "plate": "plate-1", "offset": [40, -6]},
            {"op": "select_plate", "plate": "board"}
        ]
    })
}

fn film() -> Value {
    json!({
        "drawing_memory": "plates reports used_bytes, remaining_bytes and limit_bytes in drawing_memory. Shared buffers count once. Check before adding poses.",
        "drawings": "Each glass plate holds drawings that follow each other. add_drawing adds an empty one, or a copy with copy_of, after the current one or at position, and makes it active. All painting and stroke operations work on the active drawing. The board stays the same in the whole film.",
        "change": "change_drawing sets hold (frames it stays), offset ([x, y] in whole pixels added to the plate offset) or position. delete_drawing can be taken back with restore_plate.",
        "frames": "Frames count from 1. select_frame goes to one, on plate if given. Shorter plates repeat until the longest one ends. change_film sets fps.",
        "in_betweens": "add_in_betweens paints count drawings that lead from one pose to another, by default from the active drawing to the next one. After the last drawing comes the first. Make the second pose from a copy of the first with change_strokes. ease is both (slow at both ends), speed_up, slow_down or even.",
        "render": "render_film writes the whole film to out: a looping .gif, an .mp4 that plays it repeat times, or a new folder of numbered PNG images. max_edge makes it smaller.",
        "camera": "set_camera replaces all keys of the camera. Each key has a frame and x, y (the point in the middle), zoom from 1 to 4, shake in pixels and ease (both, speed_up, slow_down, even: how it gets there). What a key leaves out stays as in the key before. Later keys make the film longer. change_plate sets distance: 1 follows the camera, 4 is far away and moves less, 0.6 is near and rushes past. render_film shows the camera. capture shows the painting itself unless camera is true. An empty list takes the camera away.",
        "look": "capture with frame shows any frame and stays on the current one. With onion true it traces the drawing before in red and the one after in blue. plates lists all drawings with their first frame.",
        "example_requests": [
            {"op": "add_drawing", "copy_of": "drawing-1"},
            {"op": "change_drawing", "drawing": "drawing-2", "hold": 2, "offset": [12, 0]},
            {"op": "select_frame", "frame": 1, "plate": "plate-1"},
            {"op": "change_plate", "plate": "board", "distance": 4},
            {"op": "set_camera", "keys": [{"frame": 1}, {"frame": 48, "zoom": 1.3}]}
        ]
    })
}

fn workflow_index() -> Value {
    json!({
        "format": "pigment-studio-workflow-index-v1",
        "workflows": WORKFLOWS.iter().map(|workflow| json!({
            "id": workflow.id, "title": workflow.title, "summary": workflow.summary,
            "describe_arguments": ["workflows", "describe", workflow.id, "--json"]
        })).collect::<Vec<_>>()
    })
}

fn render_example(output: &Path) -> Result<Value, String> {
    fs::create_dir(output).map_err(|err| format!("{}: {err}", output.display()))?;
    let recording = output.join("stroke.json");
    let preview = output.join("stroke.png");
    fs::write(&recording, EXAMPLE).map_err(|err| format!("{}: {err}", recording.display()))?;
    recording::render_modes_headless(
        &recording,
        &preview,
        &[("color".into(), ExportKind::Color)],
        None,
        false,
        false,
        8,
    )?;
    Ok(json!({"ok": true, "recording": recording, "preview": preview}))
}

/// What an agent attached to an open workbench can ask for.
const LIVE_OPERATIONS: &[&str] = &[
    "ping",
    "apply_batch",
    "capture",
    "read_strokes",
    "strokes_at",
    "change_strokes",
    "undo_strokes",
    "plates",
    "add_plate",
    "select_plate",
    "change_plate",
    "delete_plate",
    "restore_plate",
    "add_drawing",
    "change_drawing",
    "delete_drawing",
    "select_frame",
    "change_film",
    "set_camera",
    "add_in_betweens",
    "render_film",
];

/// What `--serve` can do.
pub(crate) const SERVE_OPERATIONS: &[&str] = &[
    "ping",
    "set_autosave",
    "autosave_now",
    "list_recovery",
    "run_job",
    "session_info",
    "estimate_film",
    "preflight_film",
    "open_project",
    "load_project",
    "load_recording",
    "save_recording",
    "apply",
    "bulk_apply",
    "apply_batch",
    "undo_batch",
    "move_stroke",
    "edit_stroke",
    "delete_stroke",
    "reorder_stroke",
    "strokes_at",
    "read_strokes",
    "change_strokes",
    "undo_strokes",
    "plates",
    "add_plate",
    "select_plate",
    "change_plate",
    "delete_plate",
    "restore_plate",
    "add_drawing",
    "change_drawing",
    "delete_drawing",
    "select_frame",
    "change_film",
    "set_camera",
    "add_in_betweens",
    "stream_film",
    "render_film",
    "inspect_pixel",
    "inspect_region",
    "inspect_palette",
    "inspect_custom_jars",
    "inspect_difference",
    "inspect_coverage",
    "inspect_tile",
    "inspect_scale",
    "inspect_composite",
    "list_fonts",
    "measure_text",
    "text_to_mask",
    "list_text",
    "add_text",
    "paint_text",
    "edit_text",
    "delete_text",
    "change_mix",
    "plan_scene",
    "inspect_flicker",
    "material_presets",
    "plan_clip",
    "plan_target",
    "plan_corrections",
    "inspect_view",
    "compare_sheet",
    "mix_predict",
    "palette_inventory",
    "save_recipe",
    "list_recipes",
    "get_recipe",
    "load_recipe",
    "plan_marks",
    "workspace",
    "capture",
    "brush_state",
    "render",
    "tilt_sweep",
    "texture_set",
    "set_canvas_size",
    "set_lighting",
    "workflow_start",
    "workflow_resume",
    "workflow_status",
    "workflow_frame",
    "workflow_checkpoint",
    "workflow_finish",
];

fn serve_capabilities(example: &Value) -> Value {
    json!({
        "arguments": ["--serve"],
        "transport": "One JSON request and one JSON response per line on stdin/stdout. Keep the process open between calls.",
        "operations": SERVE_OPERATIONS,
        "lettering": {
            "guide":"AGENT_TOOLS.md#lettering-in-076",
            "example":{"op":"paint_text","style":{"text":"Pocket","x":42,"y":32,"size":92,"recipe":[1,0,0,12,0,0,0,0],"relief":3}},
            "editing":"Read list_text first. Pass the full style and event index to edit_text. Use expected_revision and undo_strokes."
        },
        "reliability": {
            "guide":"AGENT_TOOLS.md",
            "autosave":{"op":"set_autosave","enabled":true,"directory":"recovery","interval_seconds":120,"keep":3},
            "discovery":{"op":"list_recovery","directory":"recovery"},
            "snapshot":{"op":"autosave_now"},
            "monitor":{"op":"run_job","directory":"job-01","request":{"op":"stream_film","out":"frames","count":4}},
            "supported_jobs":["apply","bulk_apply","load_recording","render_film","stream_film"],
            "controls":"Read progress.json in the new job directory. Create cancel there to request a stop. Inspect details.code on errors."
        },
        "safeguards": {
            "guide": "PRODUCTION_ANIMATION.md",
            "examples": [{"op":"session_info"},{"op":"estimate_film","additional_drawings":24},{"op":"preflight_film","out":"shot.gif","count":3,"looped":true}],
            "checks": "Read ready, errors and warnings before exporting. Use count for stream_film. Omit it for render_film. Plate replies warn at 70%, 85% and 95%."
        },
        "procedural":{"starters":["list_recipes","get_recipe"],"quickstart":"QUICKSTART.md","guide":"PROCEDURAL_PAINTING.md","events":["paint_grass","paint_foliage","paint_fur","paint_water","paint_clouds","paint_texture","paint_scumble","paint_recipe"],"example":{"type":"paint_grass","area":[5,5,110,110],"count":12,"recipe":[0,0,0,1,0,1,0,0],"seed":7}},
        "bulk_apply":{"diagnostics":["full","summary","minimal"],"default":"summary","profile":false,"checkpoints":false,"guide":"BATCH_PRODUCTION.md"},
        "workspace":{"example":{"op":"workspace","request":{"action":"journal_start","dir":"study","notes":"Five pigments"}},
            "actions":["journal_start","journal_note","journal_resume","journal_review","journal_checkpoint","journal_export","checkpoint_create","checkpoint_restore","checkpoint_list","checkpoint_compare","branch_create","branch_switch","branch_list","branch_delete","branch_export","region_define","region_remove","scene_set","landmark_set","study_create","study_variant","study_render","study_compare","study_export","preset_save","preset_load","preset_apply"]},
        "agent_marks":{"events":["gesture","paint_region","palette_deposit","palette_mix","palette_load","palette_gradient","palette_swatches"],
            "kinds":["sweep","polyline","flick","dab","rake","scrub","feather","scumble","stippling","drag","scrape","wash","fill","crosshatch","contour"],
            "example":{"op":"plan_marks","events":[{"type":"gesture","kind":"sweep","path":[[20,64],[80,32],[110,52]],"diameter":14}]},
            "live":"Use these events in apply_batch. Limits apply after expansion."},
        "strokes": {
            "brush_model": "New apply and apply_batch strokes use the desktop brush contact model. The matching flag (round_pressure, bristle_sweep, filbert_sweep, fan_sweep, knife_sweep or mop_sweep) is set and saved in the recording. Send it as false for the original footprint. load_recording never adds flags.",
            "report": "apply and apply_batch return strokes with id, bounds [x, y, width, height] and load_before_pct/load_after_pct, plus warnings for an empty brush, running out of paint or missing the surface.",
            "brush_load": "Percentages of a full brush. One set_mix or dip adds 25. Repeat it with clean:false to load more.",
            "validation": "Unknown fields are errors. An invalid apply or apply_batch paints nothing and keeps the revision."
        },
        "glass_plates": glass_plates(),
        "film": film(),
        "stroke_changes": {
            "find": "read_strokes lists groups, or describes strokes named by id, ids, group, indexes or inside (an outline [[x, y], ...]). strokes_at finds them by place. change_strokes edit with set_group names a part.",
            "change": "change_strokes applies up to 64 changes to finished strokes, or none, and repaints once. do is move, bend, path, edit or delete.",
            "undo": "undo_strokes takes back the latest stroke change, up to 16 in a row, until apply, a resize or a load. Batches from before a stroke change can't be undone.",
            "behavior": "Repaints the first changed stroke and everything after it, as if it had been painted that way from the start. Later brushes carry the changed paint on, so colors can change far away. guide explains how to stop or use this under Carried paint.",
            "example_requests": [
                {"op": "read_strokes", "group": "tail"},
                {"op": "change_strokes", "changes": [
                    {"do": "move", "group": "tail", "rotate_deg": 12, "pivot": [400, 300]},
                    {"do": "bend", "group": "tail", "at": [520, 310], "dy": -30, "reach": 90}
                ]},
                {"op": "undo_strokes"}
            ]
        },
        "paint_batches": {
            "revision": "Get the current revision and undo depth from ping. An accepted batch or undo advances the revision.",
            "retry": "Resubmit the same request and ID for a receipt without repainting. Reuse an ID only for its original request.",
            "limits": "64 events, 2048 stroke samples, and 1023 paint commands per batch. Oil strokes only: use apply for charcoal, ink and splatter. Only the latest retained batch can be undone.",
            "example_requests": [
                {"op": "ping"},
                {"op": "apply_batch", "id": "first-pass", "name": "First pass", "expected_revision": 0, "events": example["events"]},
                {"op": "undo_batch", "id": "first-pass", "expected_revision": 1}
            ]
        },
        "visual_feedback": {
            "capture_views":["color","grayscale","notan","blurred","mirrored","edges","saturation","temperature","wetness","thickness"],
            "physical_maps":"wetness and thickness are headless active-canvas only",
            "coordinates": "Surface-local pixels. The palette is 512 x 256.",
            "capture": "Write an sRGB PNG. An omitted region selects the whole surface. max_edge optionally downsizes without upscaling.",
            "example_requests": [
                {"op": "capture", "out": "overview.png", "max_edge": 256},
                {"op":"inspect_view","view":"notan","threshold":0.45,"out":"values.png","max_edge":256},
                {"op":"compare_sheet","paths":["overview.png","values.png"],"out":"sheet.png"},
                {"op": "capture", "out": "detail.png", "region": {"x": 150, "y": 90, "width": 120, "height": 96}},
                {"op": "capture", "surface": "palette", "out": "palette.png"},
                {"op": "inspect_palette", "x": 100, "y": 80}
            ]
        },
        "set_lighting": {
            "example": {"op":"set_lighting","lighting":{"enabled":true,"impasto_depth":1.0,"canvas_weave":0.3,"specular_sheen":0.6,"light_angle_deg":135,"light_elevation_deg":45,"neural_gloss":true}},
            "description": "Turn on studio light for captures and renders. Send lighting as null for the flat view. Paint and revision stay the same, and the recording keeps the setting."
        },
        "tilt_sweep": {
            "example": {"op":"tilt_sweep","out_dir":"tilt-views","angles_deg":[[-45,0],[0,0],[45,0]],"max_edge":512},
            "description": "Render the current canvas at 1–16 [yaw,pitch] angles within ±45 degrees. Returns lit and reflection-only PNGs and mean/peak reflection luma for each view."
        },
        "texture_set": {
            "summary": "Write an engine-ready PBR texture set: 16-bit albedo, normal, height, specular and packed roughness files, a lit 8-bit preview and a manifest.",
            "profiles": crate::texture_set::Profile::ALL.map(crate::texture_set::Profile::name),
            "options": ["name", "alpha (paint-only albedo with coverage alpha)", "smooth_height"],
            "lighting": "The recording's lighting block sets the preview look, impasto depth and neural gloss."
        },
        "example_requests": [
            {"op": "set_canvas_size", "width": 512, "height": 256},
            {"op": "apply", "events": example["events"]},
            {"op": "brush_state", "brush": "round"},
            {"op": "inspect_pixel", "x": 217, "y": 129},
            {"op": "render", "out": "stroke.png", "mode": "color"},
            {"op": "texture_set", "out_dir": "textures", "profile": "unreal", "name": "oil_panel"},
            {"op": "save_recording", "path": "stroke.json"}
        ]
    })
}

fn capabilities() -> Value {
    let example: Value = serde_json::from_str(EXAMPLE).expect("embedded example is valid JSON");
    let schema: Value = serde_json::from_str(include_str!("../docs/recording-v1.schema.json"))
        .expect("embedded recording schema is valid JSON");
    let pigments = PIGMENTS
        .iter()
        .enumerate()
        .map(|(slot, pigment)| {
            json!({
                "rack_slot": slot,
                "id": pigment.id,
                "name": pigment.name,
                "code": pigment.code,
                "opacity": pigment.opacity,
                "group": pigment.group.title(),
                "visible_in_desktop": PigmentGroup::VISIBLE_IN_STUDIO.contains(&pigment.group),
                "recipe": pigment.recipe,
            })
        })
        .collect::<Vec<_>>();
    json!({
        "format": "pigment-studio-capabilities-v1",
        "version": env!("CARGO_PKG_VERSION"),
        "executable": "pigment-studio-ink",
        "requires_repository": false,
        "production":{"commands":["--production","--production-status","--production-pause","--production-resume"],"guide":"BATCH_PRODUCTION.md","example":{"workers":0,"jobs":[{"recording":"scene.json.gz","out":"scene.png"}]}},
        "render_backend": "Direct3D 12",
        "open": {
            "arguments": ["open", "<file.pigment|reference.png>"],
            "extensions": [".pigment", ".png"],
            "behavior": "Starts a new desktop workbench. A PNG opens as a reference on a blank canvas. The process runs until the window closes."
        },
        "live": {
            "attach": "Click Attach agent in the workbench and copy the live command.",
            "arguments": ["live", "--session", "<address/token>"],
            "operations": LIVE_OPERATIONS,
            "selected_stroke": "The person turns on Move stroke and clicks strokes or parts. Name them with \"selected\": true instead of an id in read_strokes and change_strokes.",
            "capture_examples": [
                {"op": "capture", "out": "overview.png", "max_edge": 256},
                {"op": "capture", "out": "detail.png", "region": {"x": 150, "y": 90, "width": 120, "height": 96}}
            ],
            "transport": "The client forwards one JSON request and response per line to the selected workbench."
        },
        "recording_schema": schema,
        "workflows": {
            "list_arguments": ["workflows", "list", "--json"],
            "index": workflow_index(),
            "layered_portrait": {
                "transport": "--serve",
                "start": {"op":"workflow_start","workflow":"layered-portrait","out":"Portrait"},
                "status": {"op":"workflow_status"},
                "frame": {"op":"workflow_frame"},
                "checkpoint": {"op":"workflow_checkpoint","stage":"gesture","notes":"Review the silhouette"},
                "resume": {"op":"workflow_resume","out":"Portrait"},
                "finish": {"op":"workflow_finish","mp4":false}
            }
        },
        "coordinate_system": "Canvas pixels, origin at upper left, x right, y down.",
        "guide": {
            "arguments": ["guide"],
            "topics": crate::agent_skill::guides().map(|(name, _)| name).collect::<Vec<_>>(),
            "topic_example": ["guide", "BRUSHWORK.md"],
            "contents": "Painting loop, brushes, loads, layering, blending, glazing, light, metals and common fixes. Read this before painting."
        },
        "mix": {
            "arguments": ["mix", "#c89878", "#3a4a60"],
            "output": "One JSON line per color with the closest recipe, its painted color and a perceptual difference. About 2 is just noticeable."
        },
        "recipe_channels": color_mix::CHANNELS,
        "pigments": pigments,
        "metals": {
            "names": ["gold", "silver", "pearl_gold", "interference_violet", "peacock_teal"],
            "example": {"type":"service","brush":"filbert","action":{"kind":"dip_metal","metal":"gold"}},
            "behavior": "Dips add to the current load, so wipe the brush first. pearl_gold, interference_violet and peacock_teal are transparent mica. They need studio light and show best over dry black."
        },
        "material_controls": {
            "events": ["set_mix", "service (load/dip only)"],
            "field": "material",
            "alias": "sheen",
            "presets": crate::cabinet::SheenCategory::ALL.map(|category| json!({
                "preset": category,
                "material": crate::paint_material::PaintMaterial::from(category),
                "estimated": true
            })),
            "behavior": "Applies only to incoming paint. clean:false retains and mass-mixes the existing brush material. Auto Flow captures the resolved supply. Wiping/cleaning do not accept material. Saved recordings serialize numeric values. Omission retains the existing source/default rules; no desktop preference is loaded into headless sessions.",
            "examples": [
                {"type":"set_mix","brush":"round","recipe":[0,0,0,0,0,0,0,1],"material":"high_gloss","clean":true},
                {"type":"service","brush":"round","action":{"kind":"dip_rack","slot":7},"material":{"reflection_strength":0.12,"roughness":0.78}}
            ]
        },
        "quickstart": {
            "arguments": ["example", "stroke", "--out", "first-stroke"],
            "outputs": ["stroke.json", "stroke.png"],
            "recording": example
        },
        "serve": serve_capabilities(&example)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovered_stroke_example_uses_the_current_protocol() {
        let capabilities = capabilities();
        assert_eq!(capabilities["format"], "pigment-studio-capabilities-v1");
        assert!(capabilities["recording_schema"].is_object());
        let recording = recording::Recording::parse(EXAMPLE).unwrap();
        let mut tiled = false;
        let commands = recording::compile_events_dims(
            &recording.events,
            &mut tiled,
            None,
            crate::gpu::CanvasDims::new(512, 256),
        )
        .unwrap();
        assert!(commands
            .iter()
            .any(|c| matches!(c, crate::gpu::Command::Dab(_))));
        for request in capabilities["serve"]["example_requests"]
            .as_array()
            .unwrap()
        {
            serde_json::from_value::<crate::serve::ServeRequest>(request.clone()).unwrap();
        }
        let lighting = &capabilities["serve"]["set_lighting"]["example"];
        serde_json::from_value::<crate::serve::ServeRequest>(lighting.clone()).unwrap();
        for metal in capabilities["metals"]["names"].as_array().unwrap() {
            serde_json::from_value::<crate::gpu::Metal>(metal.clone()).unwrap();
        }
    }

    #[test]
    fn agent_tools_guide_requests_parse() {
        let mut count = 0;
        for line in include_str!("../docs/AGENT_TOOLS.md")
            .lines()
            .filter(|s| s.starts_with('{'))
        {
            serde_json::from_str::<crate::serve::ServeRequest>(line)
                .unwrap_or_else(|e| panic!("{line}: {e}"));
            count += 1;
        }
        assert!(count >= 24);
    }

    #[test]
    fn painting_guide_examples_are_valid_requests() {
        let mut examples = 0;
        let mut in_json = false;
        for line in GUIDE.lines() {
            if line.starts_with("```") {
                in_json = line == "```json";
            } else if in_json {
                serde_json::from_str::<crate::serve::ServeRequest>(line)
                    .unwrap_or_else(|err| panic!("{err}: {line}"));
                examples += 1;
            }
        }
        assert!(examples > 10);
        for workflow in GUIDE
            .split("workflows describe ")
            .skip(1)
            .map(|rest| rest.split(['`', ' ']).next().unwrap())
        {
            assert!(WORKFLOWS.iter().any(|w| w.id == workflow), "{workflow}");
        }
    }
}
