# Painting with Pigment Studio

For 0.7.5 see [session safety](AGENT_TOOLS.md#session-safety-in-075) and [browser checks](QUICKSTART.md#browser-checks-in-075). Allow a frame for brush meters to reconcile with GPU pigment after lift. Check the current undo count before relying on it.

In Portfolio > Agent painting choose the flower study link. Pause the live study before the first flower. Compare the dry leaves with wet petal overlaps. Take over and add a highlight from a clean brush. For game pickups check the transparent silhouette at sprite size. Follow the browser checks above to move the strokes to Windows for material maps or animation.

Try the [landscape and five-pigment palette lessons](QUICKSTART.md) before a full painting. Inspect the mixtures and choose which edges to soften.

For headless stream_film with one animated plate see [Streaming between keys](PRODUCTION_ANIMATION.md#streaming-between-keys-in-073).

See [Procedural painting](PROCEDURAL_PAINTING.md) for seven seeded oil tools, save_recipe, load_recipe and reusable layered paint_recipe events. Use `guide PROCEDURAL_PAINTING.md` from Studio.

For long headless passes use bulk_apply. For independent recordings use the resumable --production queue. Read [Batch production](BATCH_PRODUCTION.md) before choosing diagnostics, memory limits and job ownership.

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


For agents painting through `--serve`. Studio simulates oil paint: pigments mix optically, wet layers disturb each other, and brushes run out. Run `workflows describe any-subject` for the stages of a painting. Run `capabilities --json` for every field.

Use `guide list` for the embedded specialist guides and `guide BRUSHWORK.md` to print one. The installed skill includes the same files. Use [form](FORM_AND_STRUCTURE.md) to establish the drawing, [light](LIGHT_AND_ATMOSPHERE.md) to place shadows and reflections, [brushwork](BRUSHWORK.md) to distinguish materials and [storytelling](VISUAL_STORYTELLING.md) to show what happened. For small studies and comparison journals see [painting studies](PAINTING_STUDIES.md).

## The loop

For a substantial painting run `workflows describe professional` and read REFERENCE_RESEARCH.md. Follow the stages through normal agent requests. Use ART_CRITIQUE.md before accepting the final state.

For agent vision, physical palette actions, expressive gestures and durable workspaces, read [Agent tools](AGENT_TOOLS.md) via `guide AGENT_TOOLS.md`. Check `capabilities --json` for support on the running build. The desktop View menu has a Studio Inspection snapshot panel.

1. Look at the reference or picture the subject. Name the focal point, the light direction and three to five values from dark to light.
2. Choose a short palette. Use the [mixing reference](COLOR_MIXING.md) or get starting recipes with `mix "#c89878" "#3a4a60"`. Develop intermediate hues as you paint.
3. Paint one pass: a few related strokes in one `apply_batch`.
4. Read `strokes` and `warnings` in the reply, then `capture` and look at the image.
5. Keep the pass, or `undo_batch` and change one thing. Go from large shapes to small ones.

Look after every pass. Compare a 256 px thumbnail first, then a native-size crop of the part you changed. Most weak paintings come from adding detail before the big shapes and values are right.

## Painterly color practice

See [Artist judgment](ARTIST_JUDGMENT.md) for the pass review and [Color mixing](COLOR_MIXING.md) for a preflight study. Vary stroke transfer by intent. These pickup ranges are artistic starting points, uncalibrated and sensitive to wetness, pressure and brush load.

| Purpose | Suggested pickup |
|---|---|
| Clean highlights | 0.05–0.20 |
| Fine details | 0.10–0.35 |
| Controlled transitions | 0.35–0.70 |
| Wet-on-wet | 0.70–1.10 |
| Expressive blending | 1.10–1.60 |
| Strong dragging | 1.60–2.00 |

For instance, drag a sky reflection at 1.4, then load a clean brush and place a glint at 0.08. Lower pickup alone leaves previously collected color in the brush. For alla prima, skip all drying advice below. Protect a passage by leaving it alone or placing a single low-pickup mark.

Choose where color changes will express form. For sunlit leaves, lay Hansa yellow, then introduce a little phthalo blue from the shadow side. Pull across the wet boundary with a filbert using `"transfer":{"pickup":0.8,"laydown":0.35}`. Continue onto a fresh leaf without reloading. Look for yellow tips, a green turn and blue shade. If the leaf goes flat, undo and shorten the crossing. For a darker, quieter green try a touch of red in one shadow.

- **Wet-on-wet and lost edges.** Keep neighboring passages wet. Soften a receding edge with a single crossing. Keep a sharp edge near the focal point.
- **Partial loading.** Use `clean:false` on a related reload to retain color. For a double-loaded effect, sweep across two adjacent wet stripes. Check the streaks before another pass. This does not assign a separate color to each side of the brush.
- **Broken color.** Interleave short marks of two hues and leave gaps. Check the optical blend at 256 px and the individual marks up close.
- **Scumbling and glazing.** Dry to protect a passage. Skim it with broken, light fan strokes for a scumble or use the low-laydown glaze below for a continuous tint.
- **Decide after capture.** Preserve a surprising mixture if it improves the light or form. If neutrals spread, clean the brush and restore one parent hue. For exact production colors, use the solver and isolated passes.

## Set up

```json
{"op":"set_canvas_size","width":1024,"height":768}
{"op":"ping"}
```

Size the canvas first, because resizing replays the painting. 768 to 1536 px per side suits most work. `ping` returns the `revision` that the next batch must send as `expected_revision`.

```json
{"op":"apply_batch","id":"sky-1","name":"Sky block-in","expected_revision":1,"events":[{"type":"set_mix","brush":"flat","recipe":[0,0.02,0,0.8,0.18,0,0,0]},{"type":"auto_flow","brush":"flat","enabled":true},{"type":"stroke","surface":"canvas","brush":"flat","diameter":120,"auto_follow":true,"samples":[{"x":0,"y":50,"pressure":1,"timestamp_ms":0},{"x":512,"y":50,"pressure":1,"timestamp_ms":120},{"x":1023,"y":50,"pressure":1,"timestamp_ms":240}]}]}
{"op":"capture","out":"pass.png","max_edge":512}
{"op":"undo_batch","id":"sky-1","expected_revision":2}
```

`apply_batch` takes up to 64 events and 2,048 samples, and every sample must be on the canvas. Only the latest retained batches can be undone. `apply` has no undo, but lets strokes run off the edge and is required for `charcoal`, `ink` and `splatter`. A request can hold more than 64 events, but short ones let you look at the painting in between. Give strokes a `group` so you can find them later. Generate events with a short script instead of typing coordinates.

## Paint

- **Recipe order:** Hansa yellow, phthalo blue, quinacridone magenta, titanium white, ultramarine, burnt sienna, cadmium red, bone black. Parts are relative.
- **What you mix is what you get over a light ground.** One firm pass on white matches `mix`, which also says when a color is out of reach. Over dark paint the same color dries duller and greener. For glowing gold, gems or fire, lay cream or white there first, dry it, then paint the color once.
- **The canvas is already white.** Leave it bare for the lightest lights, or lay white over darker, dry paint, where it covers well.
- **Darks need black.** Equal ultramarine and burnt sienna make a mid grey. Tint bone black with a color for a rich dark.
- **Brush load:** `set_mix` adds 25% of a full brush. That covers about 135,000 px² (stroke length × `diameter`) at full pressure. Send it again with `"clean":false` to load more. Turn on `auto_flow` after `set_mix` for backgrounds and long passes so the brush refills itself.
- **Each brush holds its own paint.** `set_mix` loads only the brush it names. Load `round` before drawing with it, even if `flat` already has that color.
- **Clean for contrast.** `set_mix` wipes by default. Keep carried paint for related strokes and clean before unrelated accents.

## Wet or dry

| You want | Do this |
| --- | --- |
| Clean light over dark, crisp edges, details | `dry_canvas` first |
| Soft edges, turning form, skies, skin, fog | Paint side by side while wet, then blend |
| A transparent glaze or shadow | `dry_canvas`, then `"transfer":{"pickup":0,"laydown":0.05}`. 0.02 tints, 0.1 is strong, 0.4 is nearly opaque |
| Broken texture: grass, foam, hair, bark, cloth | `dry_canvas`, then Fan or Flat at pressure 0.3 |

Light paint over wet dark paint turns grey. If a highlight looks dirty, undo, dry the canvas and repaint it. Drying is permanent: finish blending first.

To soften one boundary, paint both sides while wet. Then wipe the Soft Mop and draw one stroke along the boundary, about as wide as the blur you want. Zigzagging lifts a visible patch.

```json
{"op":"apply","events":[{"type":"service","brush":"soft_mop","action":{"kind":"wipe","fraction":0}},{"type":"stroke","surface":"canvas","brush":"soft_mop","diameter":60,"samples":[{"x":100,"y":300,"pressure":0.6,"timestamp_ms":0},{"x":900,"y":300,"pressure":0.6,"timestamp_ms":200}]}]}
{"op":"apply","events":[{"type":"dry_canvas"}]}
```

For a smooth gradient such as a sky, interpolate between recipes and lay wet Flat bands about 20 px apart, each twice as wide as the spacing. Then draw one mop stroke along each boundary, loading the mop with that boundary's color through `set_mix` first. A wiped mop leaves a pale patch where it starts, and a dirty one drags dark color into the light. One blending pass is enough.

## Brushes

`diameter` is the width at full pressure. Pressure 0.3 is about half as wide.

| Brush | Use it for |
| --- | --- |
| `round` | Drawing, contours, details, soft-edged dabs. Taper with pressure |
| `flat` | Backgrounds, planes, buildings, straight edges. Bristle lines at low pressure |
| `filbert` | General modeling: faces, fruit, petals, clouds, leaves |
| `fan` | Grass, foliage, fur, hair, foam. Separate lines at low pressure |
| `palette_knife` | Crisp slabs: rocks, walls, highlights. Scrapes when empty |
| `soft_mop` | Blending, used wiped |

Set `"auto_follow":true` on Flat, Filbert, Fan and Knife so they turn with the stroke, or give samples an `angle_deg`. Follow the form: around a sphere, down a cheek, along a branch. Curves need a sample every 10 to 20 px. Vary size, length and direction, since identical strokes look mechanical: equal knife marks on a rock turn into bricks. For a tapered mark, ramp pressure from 0.05 up to 0.7 and back.

`charcoal` strokes draw on a separate sketch layer and `clear_sketch` removes them, so plan the composition there. `ink` flows and pools. `splatter` throws drops from a loaded brush for spray, stars or snow.

## Light, metal and mica

The default view is flat, which is best for judging color. Turn on studio light to see brush relief, gloss and metal, and to finish.

```json
{"op":"set_lighting","lighting":{"enabled":true,"impasto_depth":1.0,"canvas_weave":0.3,"specular_sheen":0.6,"light_angle_deg":135,"light_elevation_deg":45,"neural_gloss":true}}
{"op":"apply","events":[{"type":"service","brush":"filbert","action":{"kind":"wipe","fraction":0}},{"type":"service","brush":"filbert","action":{"kind":"dip_metal","metal":"gold"}}]}
{"op":"tilt_sweep","out_dir":"tilt-1","angles_deg":[[-30,0],[30,0]],"max_edge":512}
{"op":"set_lighting","lighting":null}
```

Lighting is saved with the painting and does not change the paint. It lifts the darks, so lower `specular_sheen` to about 0.35 for dark scenes, and to 0.05 to keep Old Master blacks. Paint relief fades with the sheen, so raise `impasto_depth` to about 1.7 to compensate. `dip_metal` takes `gold`, `silver`, `pearl_gold`, `interference_violet` or `peacock_teal`. The last three are mica: transparent, invisible in the flat view, and strongest over dry black. Straight on under the light above they read rose, blue and green. Their color shifts with the angle, so check with `tilt_sweep`.

`"material"` on `set_mix` sets the finish, such as `"matte"` or `"high_gloss"`.

## Subjects

- **Landscape:** paint back to front. Distance is lighter, cooler and softer. Vary every green with yellow, sienna or red.
- **Portrait and figure:** build it in one color first. Place the eye line, nose and mouth before any feature. Keep shadows as one connected shape. `workflows describe layered-portrait` has twelve reviewed stages.
- **Still life:** light side, halftone, core shadow, reflected light, cast shadow. Put the sharpest edge and brightest highlight at the focal point.
- **Animals:** silhouette and value masses first, fur along the body last, eyes sharpest.
- **Water:** reflections go straight down, darker and softer than their source. Glints are short tapered horizontal strokes, thin and close at the horizon, longer and wider apart toward the viewer.
- **Buildings:** find the horizon and vanishing points, then use Flat and Knife. Two or three wall values describe the planes.
- **Night and glow:** dry the background, glaze the glow with single dabs from wide to narrow at laydown 0.03 to 0.12, then place the light source last.
- **Abstract:** choose one dominant color, one accent and one kind of mark. Contrast texture, edge and scale.

## Change finished strokes

Find them first. `read_strokes` without a name lists the groups. A batch puts its strokes in a group with the batch's name unless you set `group`, so name parts you may want to pose: `tail`, `left-arm`. In the workbench such a group is called a part, and one click selects all of it.

```json
{"op":"read_strokes"}
{"op":"read_strokes","group":"tail"}
{"op":"read_strokes","id":"tail-3","samples":true}
{"op":"strokes_at","x":420,"y":310,"radius":12}
{"op":"read_strokes","inside":[[380,250],[560,250],[560,380],[380,380]]}
```

Then send everything one pose needs in one `change_strokes`. It applies all changes in order or none, repaints once, and one `undo_strokes` takes it back.

```json
{"op":"change_strokes","changes":[{"do":"move","group":"tail","rotate_deg":12,"pivot":[400,300]},{"do":"bend","group":"tail","at":[520,310],"dx":0,"dy":-30,"reach":90}]}
{"op":"capture","out":"pose.png","max_edge":512}
{"op":"undo_strokes"}
```

| `do` | Effect |
| --- | --- |
| `move` | `dx`, `dy`, `rotate_deg` (clockwise) and `scale` around `pivot`, which is the middle of the strokes if you leave it out |
| `bend` | Pulls what lies within `reach` px of `at` by `dx`, `dy`, less and less towards the edge. Strokes of a group bend together |
| `path` | Replaces the `samples` of one stroke |
| `edit` | `diameter`, `angle_deg`, `pressure_scale`, `brush` or `set_group` |
| `delete` | Removes the strokes |

Name strokes with `id`, `ids` or `group`. Strokes that a person painted have none of these, so use `indexes`, the `index` that `read_strokes` and `strokes_at` report, or `inside`, an outline of at least three points that takes every canvas stroke with half its path in it. To swing a limb, tail or branch, `move` with the joint as `pivot`, then `bend` the tip a little further so it does not look stiff. Several small bends look more natural than one large one: keep `dx` and `dy` below half of `reach`.

Studio repaints the first changed stroke and everything after it. The result is what you would have if you had painted it that way from the start, so the recording always describes the painting. Changing an early stroke takes longer. The last 16 stroke changes can be undone, until you use `apply`, resize or load. Batches from before a stroke change can no longer be undone.

### Make and pose parts

Turn strokes into a part once, then use its name:

```json
{"op":"change_strokes","changes":[{"do":"edit","inside":[[380,250],[560,250],[560,380],[380,380]],"set_group":"tail"}]}
{"op":"change_strokes","changes":[{"do":"move","group":"tail","rotate_deg":-15,"pivot":[400,300]}]}
```

- Check what `inside` finds with `read_strokes` before you name it. A part lies on one [glass plate](#glass-plates), so select that plate first.
- Turn a part around its joint, not its middle. Use the same `pivot` every time, or the part drifts away from the body.
- Turns add up. To swing from -15 to 15 degrees, send 30, or undo the first pose and send 15.
- `scale` also scales the brush of each stroke. Splatters keep their drop size.
- An empty `set_group` takes strokes out of their part.

### Change the strokes a person selected

An agent attached to an open workbench can use all of these operations there. When the person says "this stroke" or "these", read what they selected, then change it with `selected`:

```json
{"op":"read_strokes","selected":true,"samples":true}
{"op":"change_strokes","changes":[{"do":"bend","selected":true,"at":[210,140],"dx":0,"dy":-25,"reach":60}]}
```

If nothing is selected, ask them to turn on **Move stroke** on the right side of the canvas and click the stroke. A click selects its whole part, and a second click only the stroke. They can select others while you are attached. Read the selection again before each change. Capture the canvas after a change and say what you did. `undo_strokes` takes back your changes one at a time, as long as nothing else was painted after them. The person can also undo them later. The workbench handles canvases up to 4,194,304 pixels, without ink or gravity.

In the workbench, people do this with **Move stroke**. They click a stroke or draw a loop around several, and drag them. One stroke bends at its points, and **Add point** allows finer bends. Several strokes scale at the corners and turn at the ring around the cross, which they can drag to a joint. **Make part** gives them a name. Undo takes back every step. It works on canvases up to 4,194,304 pixels, without ink or gravity.

## Glass plates

Before a film pass in `--serve`, check [Production safeguards](PRODUCTION_ANIMATION.md#production-safeguards-in-074).

```json
{"op":"session_info"}
{"op":"estimate_film","additional_drawings":24}
{"op":"preflight_film","out":"review.mp4","max_edge":720}
```

Read current limits and drawing memory. Forecast additional editable poses, excluding holds. At 70% recheck capacity, at 85% consider streaming, and at 95% save the project. For streaming preflight include the same count and loop settings as stream_film. Check data.ready, errors and warnings before issuing the real export. Estimates depend on painted area, palette sharing and dried layers.

Plates are sheets of clear glass over your painting. Put the background on the board and everything that moves on plates above it. Then a fish can swim behind seaweed and neither has to be repainted.

```json
{"op":"add_plate","name":"Fish"}
{"op":"plates"}
{"op":"select_plate","plate":"board"}
{"op":"change_plate","plate":"plate-1","offset":[40,-6]}
{"op":"change_plate","plate":"plate-2","above":"plate-1","visible":true}
{"op":"delete_plate","plate":"plate-2"}
{"op":"restore_plate"}
```

- `add_plate` lays glass over the active plate and makes it active. Everything you paint, dry, clear, read or change goes to the active plate until `select_plate`. Every reply names the active plate and lists all of them from back to front.
- A new plate starts with clean brushes and a copy of the palette. After that each plate has its own palette, brushes, recording and undo. Mix again after you add or select a plate.
- Wet paint mixes only on its own plate, and changing a stroke repaints only its own plate. That also stops [carried paint](#carried-paint).
- Thin paint tints what lies behind it, like a real glaze. A character that has to look solid needs a coat of titanium white below its colors: paint the white shape, `dry_canvas`, then paint over it.
- For both `change_plate` and `change_drawing`, send `offset` as two signed whole pixels `[x, y]`. Positive x moves right and positive y moves down. Round each coordinate before sending it. Write `[12, -3]`, never `[12.0, -3.5]`.
- `offset` places the plate, counted from where it was painted. It doesn't add up: send `[0, 0]` to bring it home. Strokes always use the plate's own coordinates. On a plate at `[40, -6]`, paint at x 100 to see it at x 140.
- Paint past the edge of the glass is lost, so a slide can show where a shape was cut off. Leave a margin around things that slide.
- `capture` and `render` show all visible plates. To check one plate, hide the others. `inspect_pixel` and `brush_state` look at the active plate.
- The board stays at the back and can't slide. Paint a background that moves on a plate.
- Charcoal, underlayers and ink go on the board. Ink is a fixed foreground overlay across drawings and camera moves. Use dark oil on glass for moving lines. Newly painted metallic strokes carry their direction with the glass. Canvases can have at most 4,194,304 pixels.
- Ask for `{"op":"plates"}` before adding many drawings. Its `drawing_memory` reports `used_bytes`, `limit_bytes` and `remaining_bytes` for the drawing budget (3 GiB by default). Shared buffers count once. This is a snapshot of the drawing limit, not total GPU usage or a guarantee that another drawing fits. Near the limit use holds, cycles or `stream_film` for temporary poses.
- `render` to a `.pigment` file keeps the plates and their frames. `save_recording` saves only the recording on the easel, and `load_recording` starts over without plates.

### Frames

For a sequence read [Production animation](PRODUCTION_ANIMATION.md) and [Animation production tools](AGENT_TOOLS.md#animation-production-tools). Use plan_scene and the same scene object across plan_target crops. Check eight drawings with inspect_flicker. Use render_film with light_keys for animated light and tilt or transparent true for a numbered PNG sequence. Both options work together.

Every glass plate can hold several drawings that follow each other in a film. The board stays the same in the whole film. Frames count from 1.

```json
{"op":"add_drawing","copy_of":"drawing-1"}
{"op":"change_strokes","changes":[{"do":"move","group":"tail","rotate_deg":-15,"pivot":[400,300]}]}
{"op":"add_drawing","plate":"plate-1","hold":2}
{"op":"change_drawing","drawing":"drawing-2","hold":3,"offset":[12,0]}
{"op":"change_drawing","drawing":"drawing-2","position":1}
{"op":"select_frame","frame":4,"plate":"plate-1"}
{"op":"capture","out":"C:/film/frame-04.png","frame":4}
{"op":"capture","out":"C:/film/onion-04.png","frame":4,"onion":true}
{"op":"add_in_betweens","from":"drawing-1","to":"drawing-2","count":3,"ease":"both"}
{"op":"change_film","fps":12}
{"op":"render_film","out":"C:/film/fish.gif","max_edge":640}
{"op":"render_film","out":"C:/film/fish.mp4","repeat":4}
{"op":"render_film","out":"C:/film/fish-frames"}
{"op":"delete_drawing","drawing":"drawing-2"}
```

- `add_drawing` puts a drawing after the current one, or at `position`, and makes it active. With `copy_of` it starts as a copy, strokes and all, and costs almost no memory until you change it. Without it the glass is empty, with clean brushes and the palette of the drawing before it.
- Painting, reading, changing and undoing strokes work on the drawing in `drawing` of every reply. `select_frame` changes it. Each drawing has its own palette, brushes and recording.
- `hold` is the number of frames a drawing stays. At 12 frames a second, 2 is the usual pace for drawn movement and 1 is for fast action.
- Each plate repeats its drawings until the longest plate ends. A swimming tail needs one full swing, not a drawing for every frame. For a clean loop, let the length of the film be a multiple of the length of every plate.
- The `offset` of a drawing adds to the `offset` of its plate. To carry a figure across the picture while it moves, add copies of the cycle and give each a further offset.
- `plates` lists all drawings with their first frame. Other replies only count them.
- `capture` with `frame` looks at a frame and leaves you where you are. Look at each frame before you call a movement done, and at the last one next to the first.
- `"onion":true` lays an onion skin over the capture: the drawing before in red and the one after in blue, as thin outlines of the active plate. The shown drawing covers most of what lies behind it. Use it to judge the spacing: lines close together move slowly, and lines far apart move fast. It never becomes part of the painting, so take a plain `capture` for the finished frame.
- `render_film` writes the whole film with all visible plates. The name in `out` decides the format: `.gif` loops forever with at most 255 colors, `.mp4` has the best colors for its size, and a name without an ending becomes a new folder of `frame-0001.png` and so on. `repeat` plays a video several times, which short cycles need. `max_edge` makes the picture smaller. A GIF at 640 pixels or less is a good size to share.
- `add_in_betweens` paints the drawings between two poses. See [In-betweens](#in-betweens).
- `set_camera` moves the camera. See [Camera](#camera).
- `delete_drawing` can be taken back with `restore_plate` until the next deletion. A plate keeps at least one drawing.
- Make every pose from a copy of the resting pose, not from the pose before it. Then small errors don't add up.
- In the workbench, the strip below the canvas shows the drawings of each plate. People click or drag along it, and use **+ Copy**, **+ Empty**, **Hold**, **In-betweens**, **Onion** and **Play**. They save the film with **File > Share Painting > Film**. Attached agents share the strip with the person.

### In-betweens

Draw the two poses at the ends of a movement, and let Studio paint the way between them:

```json
{"op":"add_drawing","copy_of":"drawing-1"}
{"op":"change_strokes","changes":[{"do":"move","group":"tail","rotate_deg":40,"pivot":[400,300]}]}
{"op":"add_in_betweens","from":"drawing-1","to":"drawing-2","count":3}
{"op":"add_in_betweens","from":"drawing-2","to":"drawing-1","count":3,"ease":"both"}
```

- Make the second pose from a copy of the first. In-betweens match the strokes by their place in the recording, so they need the same strokes in both. Strokes that only one pose has switch halfway. `strokes_in_one_pose_only` in the reply counts them.
- `from` is the active drawing unless you name one, and `to` is the one after it. The new drawings come right after `from`. After the last drawing comes the first, so the last request above closes the loop: from the second pose back to the first.
- `ease` sets the speed. `both` starts and ends softly and suits most movement, such as a swinging tail. `speed_up` suits falling, `slow_down` suits landing and coming to rest, and `even` suits spinning and steady travel.
- Strokes that turn together swing around their common point, such as a joint, and keep their length. The largest part carries the others. A turn always takes the short way, so make another pose for more than 180°.
- To roll or spin something while it travels, turn it around its own middle and carry it with the `offset` of the drawings. In-betweens ease the `offset` too.
- Size, bends, pressure and brush angle change along the way. For a color transition, use change_mix on a copied drawing. Corresponding set_mix events interpolate pigment weights in aligned poses. Other loads come from the nearer pose.
- Each new drawing stays for one frame unless you set `hold`. `in_betweens` in the reply lists them. You stay on the drawing you were on.
- They are ordinary drawings. Look at each one, and change its strokes where the middle of the movement needs more shape. To try other settings, delete them first.
- Poses matter most. If a movement looks stiff, add a pose in the middle that is not halfway, such as a tail that bends against its swing, and put in-betweens on both sides.

### Camera

The camera moves in front of the plates like a real one. Nothing is painted again, so a move costs nothing but its frames.

```json
{"op":"change_plate","plate":"board","distance":5}
{"op":"change_plate","plate":"plate-3","distance":0.6}
{"op":"set_camera","keys":[{"frame":1},{"frame":72,"x":560,"y":330,"zoom":1.6},{"frame":80,"shake":7,"ease":"even"},{"frame":96,"shake":0,"ease":"even"}]}
{"op":"capture","out":"C:/film/camera-72.png","frame":72,"camera":true}
{"op":"set_camera","keys":[]}
```

- `set_camera` replaces all keys, so send the whole list each time. A key has a `frame`, the point `x`, `y` in the middle of the picture, `zoom` from 1 to 4 and `shake`. What a key leaves out stays as in the key before. The first one starts in the middle at zoom 1.
- `ease` says how the camera gets to that key: `both` (soft at both ends), `speed_up`, `slow_down` or `even`. Use `even` for keys in the middle of one movement, or the camera stops at each of them.
- `distance` gives depth. 1 follows the camera exactly, and `x`, `y` and `zoom` are exact there: put the main character on it. Mountains at 5 hardly move. Snow in front at 0.6 rushes past. Set the board and every plate, because all start at 1 and move together like a flat photo.
- A very near plate can end up behind the camera, and then it is gone. That happens when its `distance` is less than 1 − 1 / `zoom`, and slightly before.
- To move sideways, zoom in first. At zoom 1 there is nothing more to show at the sides. `past_the_edge` in the reply names the worst frame, where the edge of the board is stretched. A shake needs a little zoom for the same reason.
- To pull back, start close and end at zoom 1.
- `shake` is the most pixels the picture jumps, for wind, steps or a blow. 2 to 4 feels like a hand, 8 is rough. It comes and goes between keys, and it is the same every time.
- Zooming enlarges the paint, so it gets softer. Paint larger than the film and let `max_edge` make it smaller. A painting 1.3 times as large as the film stays crisp up to zoom 1.3.
- The film is as long as its last key or its longest plate. Plates repeat until then, so a still painting can have a long camera move.
- `render_film` always shows the camera. Other captures show the painting itself, where the coordinates of your strokes are right, unless you add `"camera":true`.
- One slow move says more than three fast ones. Keep a shot still when the character acts.
- In the workbench, people click the camera button in the strip, drag the picture and turn the wheel. Each change becomes a key at that frame.

## Carried paint

A brush that crosses wet paint picks some up and lays it down in its later strokes, until it is cleaned. So changing one stroke can change colors far away: move a red tail out of a blue brush's path, and the blue strokes painted later lose their red. This is real paint behavior. Decide where you want it.

| You want | Do this |
| --- | --- |
| Keep a color where it is | `dry_canvas` before you paint over it. Dry paint is not picked up |
| Paint across wet paint without collecting it | `"transfer":{"pickup":0}` on the stroke. It still covers and mixes where it lands |
| End the carrying | Clean brush: `set_mix`, which cleans by default, or `service` with `{"kind":"wipe","fraction":0}` |
| Tie two areas together | Run a loaded brush along the wet accent, not only across it, then keep painting without cleaning. Every later stroke gets the same tint until the brush is loaded or cleaned |
| A stronger trail | Raise `pickup` up to 2, or pass through the accent more than once. One quick crossing barely shows |
| A trail that weakens | Load more of the main color with `"clean":false` between strokes. Each load dilutes the accent |
| A trail that runs out | Wipe the brush, run it along the wet accent at `pickup` 2 and paint without loading. The first stroke is strong, the second a pale tint, the third almost nothing |

A little goes a long way: 2% cadmium red turns ultramarine strokes clearly darker and duller.

**Moving parts.** Put them on their own [glass plate](#glass-plates). On a single canvas, to pose a fish's tail again and again while the rest stays still, paint the background, `dry_canvas`, then paint the tail with its own cleaned brush and clean it afterwards. Only the tail and what it touches changes between poses. To let the tail color the water on purpose, paint the tail, load water color into the same brush with `"clean":false`, then paint the water strokes behind it. Bend those strokes with the tail in every pose. Make each pose with `change_strokes` on the same strokes, `render` or `capture` it, then `undo_strokes` and make the next one from the same start. Colors then stay steady, and small errors do not add up.

Check with two captures, before and after, and look away from the stroke you changed.

## Fix common problems

| Problem | Fix |
| --- | --- |
| Muddy or grey color | Dry before layering. Mix fewer pigments |
| Stroke fades or leaves gaps | The brush ran out: check `warnings`, use `auto_flow` |
| White slivers between strokes | Space rows at 0.6 × `diameter` or closer |
| Flat, weak image | Compare a thumbnail and widen the value range |
| Looks computer-drawn | Vary strokes, lose some edges, leave some brushwork |
| One mark is wrong | `strokes_at`, then `change_strokes`. See [Change finished strokes](#change-finished-strokes) |
| The background shines through a character | Paint white below it on its plate and dry it. See [Glass plates](#glass-plates) |
| A color shows up where nobody put it | A brush carried it there. See [Carried paint](#carried-paint) |

## Save

For 0.7.4 headless sessions see [Recovery and cancellable jobs](AGENT_TOOLS.md#recovery-and-cancellable-jobs). Enable opt-in native snapshots before long passes. Check session_info for errors and save explicitly before starting a job.

```json
{"op":"set_autosave","enabled":true,"directory":"recovery","interval_seconds":120,"keep":3}
{"op":"autosave_now"}
{"op":"list_recovery","directory":"recovery"}
```

Use run_job with a new directory and nested request to monitor apply, bulk_apply, load_recording, render_film or stream_film. Read progress.json externally and create cancel in that directory to stop. A cancelled paint pass keeps completed events. Check details.code before retrying.

```json
{"op":"render","out":"painting.pigment"}
{"op":"render","out":"painting.png"}
{"op":"save_recording","path":"painting.json"}
```

To continue a painting or film later, start a fresh `--serve` session and send the first request below. The reply has the same fields as `plates`. Check the active drawing before editing. For a film, for example, select the first frame on the returned plate ID and save to a new filename.

```json
{"op":"open_project","path":"painting.pigment"}
{"op":"select_frame","plate":"plate-1","frame":1}
{"op":"render","out":"continued.pigment"}
```

`load_project` is an alias. Opening replaces the current canvas, film and session undo history, so save any work first. If the file cannot be read or decoded, the current film stays open. Use `load_recording` for JSON stroke replay only.

The `.pigment` file opens in the Studio workbench with `open painting.pigment`. The recording replays the painting stroke by stroke. Paint is lost when the session closes, so save after each stage.
