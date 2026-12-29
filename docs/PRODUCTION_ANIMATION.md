# Production animation

## Resume an editable film

Save a native project before closing Studio. In a later `--serve` session, open that file to continue with the glass plates, drawings, wet paint, holds, camera and frame rate. Save a new version after editing.

```json
{"op":"render","out":"shot-01.pigment"}
```

In the new session use the plate and drawing IDs in the reply. The example assumes the first glass plate.

```json
{"op":"open_project","path":"shot-01.pigment"}
{"op":"select_frame","plate":"plate-1","frame":1}
{"op":"plates"}
{"op":"render","out":"shot-02.pigment"}
```

Check `plates.drawing_memory` before expanding a shot. The fields `used_bytes`, `remaining_bytes` and `limit_bytes` track the retained drawing budget with shared buffers counted once. Space varies with the painted area and shared copies. Check again after edits. Use holds, cycles or streamed interpolation to reduce retained drawings. Plate and drawing offsets are signed whole pixels `[x, y]`. Round absolute positions once per frame to avoid accumulating drift.

See [Procedural painting](PROCEDURAL_PAINTING.md) for seven seeded oil tools, save_recipe, load_recipe and reusable layered paint_recipe events. Use `guide PROCEDURAL_PAINTING.md` from Studio.

Use [Batch production](BATCH_PRODUCTION.md) for self-contained frame recordings. Keep shared wet state, cameras and glass plates in render_film. Check the ordered output with inspect_flicker.

Lock the scene dimensions, palette, light, thresholds and seed. Generate jitter, angle and size for the full scene grid before cropping. Subtract each crop origin from scene points and discard outside points last. Restarting a random sequence inside each crop changes which marks land on stationary features.

Paint eight consecutive drawings including a moving crop. Compare adjacent renders in scene coordinates over stationary regions only. Record mean absolute channel change and inspect the worst pair. In one reported courtyard shot this fell from 7.7 to 1.1–1.6 on an eight-bit scale. Measure scale changes separately. A fixed grid can still slide across moving forms.

Use full-resolution guides, named stroke groups and pose-specific contact shadows. Cache identical poses only when light, palette, scale and all paint inputs match. Try holding each drawing for three frames at 24 fps. Preview playback before committing a batch. Keep editable originals for revisions.

## Studio checks

Use inspect_difference between registered PNG frames with include limited to stationary areas. Inspect changed regions visually. Deliberate motion belongs outside the mask. See [Agent tools](AGENT_TOOLS.md) for requests and limits.

## Target planning

Call plan_scene with representative full-frame poses. Reuse the returned scene in plan_target with the true origin of each crop. Hold scale, spacing, material and thresholds constant. Run inspect_flicker over eight aligned renders before committing a batch. Keep the masks and scene object with the production script.

## Poses and lighting

Use change_mix on a copied pose for an eased pigment transition with add_in_betweens. Keep the order of brush loads and stroke IDs intact. Board ink is a fixed foreground overlay. Use dark oil for lines that move on the glass. Test metallic strokes on their plate under two light angles.

For delivery use render_film with light_keys and optionally transparent true for PNG frames. Test transparency on the intended background. Save the .pigment project and the export request. See [animation tools](AGENT_TOOLS.md#animation-production-tools) for exact parameters.

## Streaming between keys in 0.7.3

Use headless `stream_film` when only one glass plate moves. Keep the board and other plates static, with no camera keys. Select the animated plate. Make at least two poses by copying a drawing and changing its strokes, pigment loads or offset. Use a hold for stillness. Save a .pigment copy of your keys first.

```json
{"op":"stream_film","out":"creek.gif","count":9,"ease":"both","looped":true,"max_edge":720}
{"op":"stream_film","out":"frames","count":9,"ease":"both","looped":true,"transparent":true}
```

Choose a new .gif, .mp4 or PNG directory. The current frame rate and pose holds are preserved. Count adds 1 to 60 temporary drawings per gap. Looped adds the closing transition without duplicating the first key. Two single-frame keys with count 9 and looped true produce 20 frames. Use up to 3,600 frames. Light keys use the final frame numbers. Transparent output requires PNGs and a hidden board. The canvas and key poses still need to fit in memory. Only one generated drawing is retained at a time and two PNG encoders can work in parallel.

For an interrupted PNG sequence, inspect the last contiguous set of completed frames. Reissue the identical request with `start_frame` set to the first missing frame, counted from 1. Studio decodes earlier PNGs and checks dimensions. It refuses to overwrite later files. Move any later frames aside first. Use a fresh directory when the artwork, timing or settings have changed. Resume does not compare the content of earlier images to the current keys. A failed GIF or MP4 export must restart from the beginning.

For editable in-betweens use add_in_betweens. Use render_film for cameras or multiple animated plates. Independent recording sequences can still use [Batch production](BATCH_PRODUCTION.md).
