# Game asset production

See [Procedural painting](PROCEDURAL_PAINTING.md) for seven seeded oil tools, save_recipe, load_recipe and reusable layered paint_recipe events. Use `guide PROCEDURAL_PAINTING.md` from Studio.

Use [Batch production](BATCH_PRODUCTION.md) for independent PNGs and maps. Group jobs of similar complexity so automatic worker selection has comparable timings.

Establish the display size, projection, background and lighting from the game. Sketch the set together and finish one representative sample. If a review is planned, show silhouettes before committing the full set.

Paint at 1.5–2 times delivery size as a starting trial. Share a light direction and palette. For damaged variants preserve major planes and break the clean accents into shorter, duller marks. Check transitions between healthy and damaged states.

Composite each piece over actual terrain in the game camera. In the field report a dark tree disappeared at 60 pixels. Five pale, wide limbs restored readability. Fix silhouette and value before increasing detail.

Preserve atlas coordinates. Isolate a replacement patch and compare unchanged regions. If a layout changes, update its UVs and deliver the matching models together. Test mip levels and neighboring atlas cells for bleeding.

## Studio checks

Use inspect_scale for delivery size and inspect_composite with the actual terrain background. Reassess silhouette contrast before refining detail. See [Agent tools](AGENT_TOOLS.md) for requests and limits.

## Target planning

Use plan_target on an untiled asset with a shared palette and plan_clip for individual silhouettes. Inspect on the game background. Use the separate tiling workflow for repeating ground. See [Agent tools](AGENT_TOOLS.md) for the protocol.
