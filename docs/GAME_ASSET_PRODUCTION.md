# Game asset production

## Sprite loops in 0.7.5

Open **Portfolio > Game assets** to inspect Harbour Light and Marsh Wind. Use the arrows to pause and step across the last-to-first boundary. Change speed or toggle the light background to look for jitter and thin edges. Expand the sheets or download either transparent PNG.

Import each 2048 × 1024 sheet as eight columns and four rows with zero margin and spacing. Slice 256 × 256 cells from the upper left, continuing left to right and top to bottom. All 32 frames form one 1.6-second loop at 20 fps. Do not trim cells individually. Keep the same pivot throughout.

| Study | Motion to check |
| --- | --- |
| Harbour Light | Pin the ring at (128, 26) in each cell. Rotate the cage around it and delay the flame. |
| Marsh Wind | Anchor the roots near (128, 208). Delay the wind along the bank, taper the leaf tips, and give the dragonfly and ripples independent rhythms. |

For a new set choose the cell size and rate for the game. Build contact poses and extremes before adding highlights. Use plan_clip to keep distinct planes readable at small sizes. Leave a transparent border and inspect every frame at target scale. Enable nearest filtering for crisp pixels. Add extrusion before packing with linear filtering or mipmaps.

From a source checkout run `python scripts/portfolio-sprites.py` after a Windows release build with FFmpeg on PATH. This renders each pose through the desktop engine and replaces both browser sheets. The temporary recordings are discarded. To keep custom variations, save the recordings and change the output names first.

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
