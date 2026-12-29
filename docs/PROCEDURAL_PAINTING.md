# Procedural painting

## Starter library in 0.7.4

See [Quickstart](QUICKSTART.md) for all ten IDs. Use list_recipes to discover sizes and costs. Pass the ID directly as the recipe or edit the event returned by get_recipe. For independent copies change each layer group before painting. Reuse a fixed seed to keep stroke positions stable.

```jsonl
{"op":"list_recipes"}
{"op":"get_recipe","id":"aged_wood"}
{"op":"plan_marks","events":[{"type":"paint_recipe","recipe":"aged_wood","offset":[0,0],"scale":1,"seed":7}]}
```

Choose a tool as an event inside `plan_marks`, `apply`, `apply_batch` or `bulk_apply`. The tools paint oil on the current surface of the canvas. Each pass loads its brush with a normalized eight-channel pigment recipe and switches on Auto Flow. The recording contains the resulting loads and strokes. Keep the recipe separately for future variations.

| Event | Mark and default brush | Direction in degrees | Diameter and length in pixels |
| --- | --- | ---: | --- |
| paint_grass | Clumps of lifting round blades rooted near the bottom | -90 | 3, 55% of height |
| paint_foliage | Clustered filbert leaves | -30 | 12, 18 |
| paint_fur | Curved round strands following a common flow | 70 | 3, 28 |
| paint_water | Broken bands of filbert reflections | 0 | 4, 22% of width |
| paint_clouds | Arched soft mop strokes with wet pickup | 0 | 42, 32% of width |
| paint_texture | Angular flat brush marks | 20 | 8, 14 |
| paint_scumble | Light, broken fan strokes | 0 | 24, 55 |

## Plan a patch

```json
{"op":"plan_marks","events":[{"type":"paint_grass","area":[20,20,160,100],"count":24,"seed":9,"recipe":[0,0,0,3,0,2,1,0],"group":"reeds","clip":true}]}
```

Review the plan, change the operation to `apply` to paint and capture the result. For larger headless passes use `bulk_apply` with summary diagnostics. Each layer costs count plus two events. Allow at most 960 strokes per layer and 1,024 expanded events per recipe. Keep undoable passes within 64 events and 2,048 samples. Split large jobs into spatial patches with distinct seeds. Check for clipped or empty strokes with full diagnostics.

- Required fields are `area` as [left, top, width, height], `count` for density and `recipe` as eight nonnegative pigment weights with a positive sum. Fit the area inside the canvas. Pen centers stay inside the patch. Brush edges can extend past it. Use `clip:true` for a hard rectangular edge on untiled oil, rounded outward to whole pixels.
- Set `seed` to a nonnegative integer. Use `group` to select marks later. Set `direction` from -360 to 360 clockwise from right, `diameter` from 1 to 512, `length` from 1 to 2,048 and `variation` from 0 to 1 (default 0.65). Zero variation retains seeded placement. Override `brush` with round, flat, filbert, fan, palette_knife or soft_mop.
- `pressure` sets peak pressure from 0.01 to 1. `pickup` ranges from 0 to 2 and `laydown` from 0 to 1. Use `clean:false` to carry residual pigment on the same brush. Keep the starting paint and brush state consistent for comparisons.

## Save a layered technique

In a headless session choose a new JSON filename in an existing folder. Saving and loading leave the canvas alone. This example places shadow grass first and adds a sparser warm pass while wet.

```json
{"op":"save_recipe","path":"reeds.json","recipe":{"name":"Salt grass","layers":[{"type":"paint_grass","area":[0,0,180,120],"count":28,"seed":43,"diameter":5,"recipe":[0,0,0,3,0,4,2,0]},{"type":"paint_grass","area":[0,0,180,120],"count":12,"direction":-65,"clean":false,"recipe":[1,0,0,6,0,1,2,0]}]}}
{"op":"load_recipe","path":"reeds.json"}
```

Take the returned `data.event` from either response. In Python, with a helper that returns the response data, use

```python
event = ask("load_recipe", path="reeds.json")["event"]
event.update(offset=[200, 310], scale=1.25, seed=18)
ask("plan_marks", events=[event])
ask("apply", events=[event])
```

The event has type `paint_recipe` and contains the recipe inline. Layer order controls wet overlap. Instance scale (0.01 to 32) scales coordinates about the origin, lengths and diameters before the pixel offset is added. Final dimensions must fit the tool limits. The instance seed combines with layer order and layer seeds. Use up to 32 layers. Names and groups allow 128 UTF-8 bytes. Optionally store a `lighting` object in the recipe using the set_lighting format. To adopt it explicitly send the returned non-null lighting through set_lighting before rendering.

## Art direction

Plan masses before texture. Block the tree silhouette, use two foliage passes for clusters and reserve sharp leaves for lit edges. Turn fur along anatomy with several small patches. Lay a reflection in broad values before adding thin water marks. Break cloud edges with sparse scumble. Keep animation seeds fixed for stationary features and check flicker. Inspect game assets at delivery size and check tile joins. For multiple independent assets save each expanded recording and follow [Batch production](BATCH_PRODUCTION.md).
