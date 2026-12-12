# Koi in the Moonlight

Two koi circle a broken moon. A vermilion back and a pearl belly echo the warm and cool edges of the reflection. Look for the thin glints on the fins and the rings around the whiskers.

## Viewing

Open **Koi in the Moonlight.html** locally in a WebGL 2 browser. Drag across the pond to tilt it. Switch on **Reflection only** to see which marks catch the light. The viewer shades exported material maps. The editable project retains the actual paint.

The orbit GIFs hold the canvas still while the directional light makes one clockwise turn at 72° elevation. Both loop in 16 seconds. The PNG is the full 2048 × 2048 Studio render.

## Painting

Open the **.pigment** file with a PIGMENT3 build of Pigment Studio. The paint is dry and ready to overpaint. The project includes four custom mixes sampled from the painting. To play the JSON stroke recording, begin on a blank 2048 × 2048 canvas. Applying a recording appends to the current painting.

This piece was painted procedurally through Studio's native recording format. All six oil brushes are present. The charcoal guide was cleared after blocking in the water. Ink reeds, splatter, gravity and fifty drying passes are part of the recording. The six finish categories are starting recipes. Wet mixing and layering determine the actual surface.

To regenerate the still with a release build from the repository root, run

```powershell
target/release/pigment-studio-ink.exe --render "artifacts/koi-in-the-moonlight/Koi in the Moonlight.json" --out "target/Koi.png"
```

The distribution ZIP also includes a Three.js PBR texture set. Follow the included manifest for map packing and color spaces.
