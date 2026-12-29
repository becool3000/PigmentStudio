---
name: pigment
description: Paint a picture in Pigment Studio, the physically based oil painting app. Use when asked to paint, sketch or illustrate something with Pigment or Pigment Studio, to copy or study a reference in oils, to continue or fix a .pigment painting, or for /pigment. Covers any subject, including landscapes, portraits, still life, animals, buildings and abstracts.
---

# Paint with Pigment Studio

## Protect the painting in 0.7.5

Identify the host before painting. Use Windows `--serve` for agent commands. Read [Session safety](AGENT_TOOLS.md#session-safety-in-075) before clearing, undoing or checking a wet load. Save a new .pigment checkpoint before a destructive pass. Read the available undo depth after large operations. Use brush_state to check pickup and inspect_pixel to verify actual paint. In the browser prototype follow [Browser checks](QUICKSTART.md#browser-checks-in-075). Keep the speed test in its own tab. Open Portfolio for films, the train timelapse and downloadable game loops. Use Paint along below a video to open a live study and Take over. For desktop work save a Windows recording from File, render it to a new .pigment file and open_project in a fresh session. Compare against the exported PNG before editing. On constrained hardware use the 512 px browser canvas. To recover completed strokes reload the same tab while session storage is available. For engine changes run scripts/web-parity.ps1 from a source checkout as described in TESTING.md. Check wet state as well as pixels.

## Starter lessons for Claude Code, Codex and Gemini

Read [Quickstart](QUICKSTART.md) for seven runnable lessons. Use scripts/quickstart.py with a fresh --out directory, or drive --serve directly. Check capabilities for list_recipes, choose an ID and inspect get_recipe before editing its layers. Plan a single 256 by 144 patch with paint_recipe, then apply once and inspect the PNG. Use the assets lesson to preview all ten. Use resume for editable projects and recover for interrupted PNG sequences.

## Procedural oil and reusable recipes

Read [Procedural painting](PROCEDURAL_PAINTING.md) for paint_grass, paint_foliage, paint_fur, paint_water, paint_clouds, paint_texture and paint_scumble. Check capabilities for 0.7.2 support. Start with a small seeded patch and plan_marks. Review its silhouette and wet pickup before bulk_apply. Vary density by depth, preserve rest areas and finish focal edges by hand. Save approved layers with save_recipe. Reuse load_recipe’s event with a new offset, scale or seed through paint_recipe. Keep the same seed across animation frames. Save the expanded recording too.

## Choosing a production path

Read [Batch production](BATCH_PRODUCTION.md) for the 0.7.1 commands. Check `capabilities --json` first, especially with an older install. In a headless session test the brush with `apply`, then use `bulk_apply` for ordered passes (summary by default, optional profile). Review the painting after each pass. Use regular `apply_batch` for live, undoable work.

For several independent recorded assets, prepare one job per PNG and run `python <skill>/scripts/studio.py cli --production queue.json`. Start with automatic worker selection. Monitor with `--production-status`, use `--production-pause` and `--production-resume` with the same manifest. After an interruption run the original command again. Recheck the finished images at delivery size. Preserve wet dependencies and plate animation in one Studio session.

## Animation

For a game loop read [Sprite loops](GAME_ASSET_PRODUCTION.md#sprite-loops-in-075). Lock the pivot, pose contacts and extreme positions first, then add secondary motion. Review the wrap in both directions and inspect transparency on dark and light backgrounds. In Portfolio > Game assets use the arrows to step through The Marsh Road. Harbour Light and Marsh Wind each use 32 frames at 20 fps, arranged eight across and four down. Pin the lantern ring or grass roots, stagger the flame or leaf motion and keep the same texture seed across poses.

On 0.7.4 check [Production safeguards](PRODUCTION_ANIMATION.md#production-safeguards-in-074). In --serve start with {"op":"session_info"} to inspect GPU, canvas, timeline, operations and limits. Before adding poses use {"op":"estimate_film","additional_drawings":24} with your actual new drawing count. Exclude holds. Read likely_to_fit and projected_warning_percent. Recheck plates after edits. At 70% forecast again, at 85% prefer holds or streaming, at 95% save a new .pigment first.

Before rendering change the intended operation to preflight_film with the actual out path. Include count for streaming only. Check data.ready even when ok is true. Resolve errors and review warnings. Compare disk space with the uncompressed estimate. Restore render_film or stream_film to export. Recheck after changes.

For a saved painting or film, check capabilities for `open_project`. In a fresh headless session send `{"op":"open_project","path":"shot.pigment"}`. Inspect the returned active plate and frame before editing. Save a new .pigment version with render. JSON recording replay loses other drawings. Before expanding a film, call plates and check drawing_memory.remaining_bytes against limit_bytes. Use holds, cycles or stream_film when space is tight. Send change_plate and change_drawing offsets as signed integer pixels [x,y], rounded from absolute positions.

For a single moving glass plate read [Streaming between keys](PRODUCTION_ANIMATION.md#streaming-between-keys-in-073). Use stream_film with count and optional looped for temporary in-betweens. Resume PNGs with start_frame only when the keys and settings match. Keep cameras and multiple moving plates on render_film.

Read [Production animation](PRODUCTION_ANIMATION.md) and the [animation requests](AGENT_TOOLS.md#animation-production-tools). Use plan_scene once per shot and reuse scene with each plan_target crop origin. Measure stationary regions with inspect_flicker on eight frames first. For pigment transitions change_mix on a copied pose before add_in_betweens. Board ink stays in front. Paint moving lines in oil. Supply light_keys to render_film for a light and tilt sweep. For transparent delivery use transparent true with a new PNG folder. Save the project, scene object and export settings.

## Production painting

For a target-guided painting, read [Target-guided painting](TARGET_GUIDED_PAINTING.md) and [Agent tools](AGENT_TOOLS.md). Query material_presets, then use plan_target on a registered study. Keep the returned palette, preview a few events with plan_marks, checkpoint and apply the chosen gestures. Work through block, model and selective detail. Inspect between pages. Use include and protect to preserve successful passages. Use plan_clip for hard polygon or PNG boundaries on untiled oil strokes. Keep expressive work freehand when no target is needed.

Use [Agent tools](AGENT_TOOLS.md) for the six headless checks. Compare registered studies with inspect_difference, locate holes with inspect_coverage and exclude approved areas with protect. Review the mask and plan_corrections gestures before applying a small test. Planned repairs now constrain pickup and deposition to selected spans. Recheck with inspect_tile for repeats, inspect_scale for delivery size and inspect_composite on the intended background.

Choose the relevant guide below with `guide TOPIC.md` or open the installed file. Treat reported project settings as starting points. Keep expressive work wet when requested. For precise work start with a flat study, follow the form with broad marks and repair only unintended differences in unlit color or coverage. Inspect corners at full size and test at delivery scale. Keep one scene grid and palette across animation crops. Test eight drawings first.

For repeating textures press T or send `{"op":"apply","events":[{"type":"set_tile","enabled":true}]}`. Send false to disable. Check the four joins. Save compact recordings with `{"op":"save_recording","path":"painting.json.gz"}`. Plain JSON still works. Expanded gzip input is limited to 512 MiB.

- [Target-guided painting](TARGET_GUIDED_PAINTING.md)
- [Stroke direction](STROKE_DIRECTION.md)
- [Material recipes](MATERIAL_RECIPES.md)
- [Production animation](PRODUCTION_ANIMATION.md)
- [Game asset production](GAME_ASSET_PRODUCTION.md)
- [Seamless textures](SEAMLESS_TEXTURES.md)
- [Paint coverage](PAINT_COVERAGE.md)
- [Metallic painting](METALLIC_PAINTING.md)
- [Batch production](BATCH_PRODUCTION.md)
- [Production quality checks](QUALITY_ASSURANCE.md)


Read the [mixing reference](COLOR_MIXING.md) (in a source checkout, [docs](../../../docs/COLOR_MIXING.md)) and Studio's guide. `S` below means `python <this skill's folder>/scripts/studio.py`.

## Start

### Protect long sessions in 0.7.4

Check capabilities for set_autosave and run_job. Read [Recovery and cancellable jobs](AGENT_TOOLS.md#recovery-and-cancellable-jobs). With --serve check session_info.latest_recovery or list_recovery with the original directory when resuming. Inspect the candidate before replacing current work. Use open_project on its path and save to a fresh working filename.

For opt-in native recovery send {"op":"set_autosave","enabled":true,"directory":"recovery","interval_seconds":120,"keep":3}. Check session_info.autosave.error and use autosave_now before long jobs. The timer saves between requests and while idle. Re-enable each session. Keep the final project separate.

For monitored apply, bulk_apply, load_recording, render_film or stream_film wrap the request in run_job with a fresh directory. Read progress.json from another process. Create cancel in the job folder and wait for the reply. On failure inspect error and details.code, field and suggestion. A cancelled painting keeps completed expanded events. Inspect before retry or reopen a snapshot. A cancelled recording load keeps the prior film. Resume streamed PNGs only after checking the contiguous prefix with preflight_film.

For representational art use REFERENCE_RESEARCH.md before painting. Research and reference-first request web observation. Offline skips the web. Imagination favors invention. Master-study examines decisions in a named work. Respect supplied-source limits. Record source links and observations.

For /pigment professional use `S cli workflows describe professional` in step 3. Follow its eleven stages using regular headless commands and a workspace journal. Combine with palette and drying directions. Read relevant topics from the installed folder or repository docs. Try competing compositions and compare color keys. Revisit references and perform a subtraction critique before export.

- REFERENCE_RESEARCH.md for reference selection.
- OBSERVATIONAL_PAINTING.md for visual measurement.
- COMPOSITION_AND_DESIGN.md for Notan and hierarchy.
- COLOR_HARMONY.md for color keys.
- TRADITIONAL_METHODS.md for method selection.
- BRUSHWORK_RHYTHM.md for mark economy.
- ART_CRITIQUE.md for final review.
- SUBJECT_STUDIES.md for subject-specific cues.

1. Work in a new folder for the painting. Paths in requests resolve against the folder where you run `start`.
2. Run `S cli guide` and read all of it. It has the request formats, brush behavior, wet and dry rules, and fixes.
3. Run `S cli workflows describe any-subject` for the stages. For a portrait, run `S cli workflows describe layered-portrait` instead.
4. Run `S start`. The first start can take a few minutes. If it prints `Still starting`, run it again.

If Studio is not found, ask the user to open it once, which updates this skill. If that does not help, ask where it is and set `PIGMENT_STUDIO` to that path.

To paint on a canvas the user already has open, ask them to click **Attach agent** and paste the live command. Pipe requests into that command instead of using `S send`. It accepts only `ping`, `apply_batch`, `capture`, `read_strokes`, `strokes_at`, `change_strokes`, `undo_strokes` and the glass plate requests (`plates`, `add_plate`, `select_plate`, `change_plate`, `delete_plate`, `restore_plate`) and film requests (`add_drawing`, `change_drawing`, `delete_drawing`, `select_frame`, `change_film`, `set_camera`, `add_in_betweens`, `render_film`). `capture` and `render_film` need an absolute path. When they say "this stroke", they mean the one they clicked with **Move stroke** on. See "Change the strokes a person selected" in the guide.

For animation, or a painting with parts that have to move on their own, read "Glass plates" and "Frames" in the guide first.

## Paint

Read ARTIST_JUDGMENT.md beside this installed skill or in the checkout's docs directory. Plan the light, temperature, value groups and quiet areas. For a major work, first run the palette study in COLOR_MIXING.md on a separate canvas. Vary pickup by purpose. Review each capture using the critique questions and stop when further marks would weaken the painting.

Choose only the specialist guides relevant to this piece. Look beside this file when installed or under `docs/` in the source checkout. With just the executable use `S cli guide list` and `S cli guide BRUSHWORK.md` or another listed name.

| Decision | Read |
|---|---|
| Inspection, local references, palette actions, gestures, studies, protected areas, branches and persistent painting journals | AGENT_TOOLS.md |
| Gesture, perspective, weight and connected silhouettes | FORM_AND_STRUCTURE.md |
| Material marks, edges, texture and grouping | BRUSHWORK.md |
| Directional light, depth, weather and water | LIGHT_AND_ATMOSPHERE.md |
| Evidence of an event, mood or place | VISUAL_STORYTELLING.md |
| Thumbnails, study requests, comparisons and experiments | PAINTING_STUDIES.md |

For a complex scene, plan the structure, light and one visible clue to its story. Test value masses on a separate canvas. Keep a short checkpoint journal for multi-pass work. Record which passages to protect, what needs work and why. A study may be the entire requested deliverable.

Use `S cli capabilities --json` to confirm available operations and `S cli guide AGENT_TOOLS.md` for live and headless examples. Read that guide before using the new operations. Prefer native gestures to reimplementing stroke geometry. Inspect the thumbnail, value groups and one meaningful crop. Review a real reference if one is available. Test uncertain marks in a separate study or branch. Use negative space to simplify silhouettes. Examples are choices, never a checklist of objects to add.

For complex headless paintings use journal_start in a new folder. Save landmarks and lighting with scene_set. Checkpoint successful stages with descriptive notes, protect important contacts, and compare against the earlier state before accepting an experiment. Checkpoint the final head before closing. To resume, use journal_resume in a fresh session. Keep films and plates in full projects.

Write a short script for each pass that prints JSON requests, then send them:

```
python pass3.py > pass3.jsonl
S send pass3.jsonl
```

End each pass with a `capture`, then open the image and look at it before you plan the next one. Sending stops at the first failed request.

Default to painterly mixing. Pick a small family of pigments and name two places where one color should turn into another. Pull a second color through a wet first stroke with pickup enabled. Carry it into the next mark. Leave both parent colors visible around the mixture. Inspect before drying. Keep the best streaks and use a clean brush for isolated accents. Use tested ratios or `S cli mix "#c89878" "#3a4a60"` for anchor colors. Skip any older guide advice to premix every color.

Interpret these optional words after /pigment as painting directions, not CLI flags. Honor the user's subject, palette and constraints first.

| Direction | Practice |
|---|---|
| traditional | Mix secondaries, neutralize shadows with complements, glaze over dry passages. |
| alla-prima | Work wet throughout. Never dry the canvas. Start with one or two pulls per transition. |
| five-pigment | Choose exactly five channels including white if used. Check the recording before reporting the count. |
| expressive | Use large directional strokes and preserve visible streaks. |
| economical | Solve each large shape with as few marks as practical. |
| plein-air | Use a short palette, natural light and atmospheric perspective. |
| master-study | Study values, temperature and brushwork in a reference. |
| color-study | Explore pigment relationships and deliver the swatches unless a finished piece is also requested. |
| value-study | Deliver a small painting in three to five values. |
| composition-study | Compare thumbnail arrangements and recommend one. |
| finished-painting | Use the studies to guide a full painting and save the final artwork separately. |
| impressionist | Place broken warm and cool strokes side by side. Check their optical mix at thumbnail size. |
| limited-palette | Declare the chosen channels first and stay within them, including tints. |
| experimental | Try stronger pickup and partial reloads. Keep a checkpoint before each experiment. |
| precise | Match targets with the solver, clean between colors and isolate edges as needed. |

- Look at the reference yourself with your image tool. Studio cannot see it.
- Judge the image, not the replies. A pass that ran without errors can still look wrong.
- Combine directions freely, e.g. `/pigment plein-air five-pigment alla-prima`. Preserve explicit palette and drying constraints across every pass. Name one problem for the next pass or stop.
- Undo a bad pass instead of painting over it.
- Brushes carry wet paint into later strokes. Read **Carried paint** in the guide before you change finished strokes or pose something. Give parts that may move their own `group`.

## Finish

Save the `.pigment` project, a PNG and the recording as the guide shows, then run `S stop`. Show the user the PNG, and tell them where the project is and that Studio can open it. Say plainly what you would still improve.
