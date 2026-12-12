# After the Rain

A 768 × 640 nocturne painted through the public agent API. The same blue recipe appears in a matte wall and glossy pavement. The scene also uses an intimate wet blend, three independently loaded Flat lanes, paint harvested into a custom jar and picked up with a palette knife, and Auto Flow for the neon accents.

Pixel inspection before the final Dry reported strength and roughness of 0.12 / 0.78 on the blue wall, 0.99 / 0.17 on the blue puddle, and 0.47 / 0.52 on the wet blend. The nine-angle sweep measured whole-canvas mean reflection luma from 15.93 to 48.74 on the 0–255 display scale. After Dry, all sampled wet mass was in the dry layer, and each paired lit and reflection image differed by at most one channel value. A fresh render of the recording matched the final canvas pixel for pixel.

Run `python artifacts/after-the-rain/paint.py` with a current release build and Pillow installed to regenerate the editable project, PNGs, and reports. The sweep images are saved in `before-dry` and `after-dry`.

## Offline browser viewer

Open [After the Rain.html](After%20the%20Rain.html) directly in a WebGL 2 browser. Drag or use the yaw and pitch sliders. The reflection toggle shows the same physically shaded surface with the paint's diffuse color removed. The room lighting is generated in the browser, so its highlights approximate Studio's lighting.

Studio can export the same kind of file using **File → Share Painting → Interactive Painting (HTML)**. The generated file includes Three.js and its license, four texture maps, the starting tilt, and the lighting settings used by the browser viewer.

To update the embedded viewer runtime after editing its source, run:

```powershell
npm install --prefix target/offline-viewer three@0.180.0 esbuild@0.25.12
python artifacts/after-the-rain/viewer/build.py
```

Studio uses the checked-in bundle. Node and Python are only needed to rebuild that bundle.
