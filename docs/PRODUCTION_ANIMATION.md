# Production animation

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
