# Pigment Studio

*Authentic color mixing. Wet paint mechanics. Tactile digital oil painting.*

Pigment Studio is a standalone Windows desktop workbench for wet oil painting with a pen tablet or mouse. Instead of blending RGB values like a standard digital paint program, it simulates real pigment interactions—such as tinting strength, optical scattering, and physical transfer—using 31-band Kubelka-Munk theory implemented in WGSL compute shaders on Direct3D 12.

## Technical direction

- **Native Rust + DX12 Stack:** Built with `wgpu` on Direct3D 12 for compute and rendering, `winit` for windowing, `egui` for studio chrome, and an extracted MIT `pigment-engine` crate.
- **Spectral Colorimetry:** Kubelka-Munk absorption ($K$) and scattering ($S$) across 31 wavelength bands (CIE 1931 2° observer, 400–700 nm under D65) with Saunderson surface boundary optics (`k2 = 0.60`) and Kubelka 1954 optical strata transfer over dried layers.
- **Low-Latency Stylus Input:** Native Win32 pointer window subclassing (`WM_POINTERDOWN`, `WM_POINTERUPDATE`, `WM_POINTERUP`) captures sub-pixel coordinates and hardware pressure curves while ignoring stationary pressure drops on lift-off.
- **Dynamic GPU Texture Atlas:** Unified GPU storage holding variable-dimension canvases (`128 × 128` up to `4096 × 4096` / 4K UHD), the `512 × 256` mixing palette, independent brush reservoirs, custom jars, `dry_canvas` / `dry_substrate`, `ink_canvas`, and `sketch_canvas`.
- **Swept-Capsule Brushes & Ballistic Tools:** All 6 oil brushes (**Round, Flat, Filbert, Fan, Palette Knife, Soft Mop**, up to `300 px`) use continuous swept-capsule integration (`280–450 FPS` at 4K UHD), alongside **Ink Pen**, **Charcoal**, **Jackson Pollock Splatter / Sling**, and **GPU Gravity & Viscosity** simulation.

## Workspace layout

Pigment Studio opens a draggable Windows splash on a separate message loop while the main workbench initializes. Each startup shader has a progress bar that advances at pipeline and compiler milestones. A brush paints across the header and a studio quip changes every four seconds. The splash dismisses when the workbench window is shown, even on fast cached starts.
The native title bar uses Pigment Studio's two-stroke mark.

- **Menu bar & Top toolbar:** `File` (including `New Painting…` for presets and custom blank canvas sizes, `.pigment` save/load, `Open Demo`, Reference/Underlayer import, Share Painting and Export Assets), `Edit` (64-step Undo), `Canvas` (Dry Canvas `Ctrl+D`, Seamless Tiling `T`), `Layer`, `Tools`, `View` (`⚡ FPS` HUD), and `Help` (`Keyboard Shortcuts…`).
- **Left canvas viewport:** Pan with Shift and pen hover, Shift and mouse drag, or right-drag. Scroll to zoom at the cursor. The FPS overlay starts off and can be enabled from the toolbar or View menu.
- **Canvas tilt experiment:** The directional pad beside the canvas tilts the preview up to 45° on each axis under the fixed studio light. Drag the pad or focus it and use the arrow keys. Pen and mouse strokes follow the projected canvas while tilted.
- **Diagnostic notes:** Select **Note**, click the canvas, enter a description, and choose **Pin & capture**. The note saves a screenshot of the canvas viewport at its current tilt. **Copy note** copies the report as text for chat. **Open evidence folder** opens its shareable `note.json` and `canvas.png`.
- **Dry canvas:** After **Dry** or `Ctrl+D`, a brief confirmation appears at the canvas edge. **Undo Dry canvas** restores the previous paint state when drying is the latest undo step.
- **Right workbench dock:** Space toggles the painting and pigment dock. Pigments and painting controls sit side by side at wider sizes and switch via Paint and Pigments tabs in narrower windows. The optional Codex panel also opens on the right.
  - **Paint column order:** Mixing palette, brush maintenance, then the brush rack and settings. The whole column can scroll in short windows.
  - **Mixing palette (`512 × 256`):** Dedicated wet surface for mixing colors and sampling into up to **64 custom jars**. The eyedropper on `Fill Jar` identifies the sampling control for both palette and canvas. A spot without wet or dried paint fills no jar, and sampling stays on. In a narrow window, sampling opens Pigments and scrolls the new jar into view.
  - **Brush rack:** Round, Flat (live Left, Middle and Right load meters, with individual dip and clean controls), Filbert, Fan, Palette Knife, and Soft Mop, plus Splatter / Sling (with 5 presets), Ink Pen, Charcoal, and Eraser.
  - **Brush maintenance:** Size, Spinning cursor, Wipe rag, and Clean brush stay together directly above the rack. The rag shows the removed paint from the latest swipe (`-10%` load) and Clean brush clears the load. Ink size follows pressure, and brush cleaning is unavailable for ink and sketch tools.
  - **Layers panel:** Switch between **Paint** and **Sketch** (Charcoal), toggle **Reference** visibility (`R`), and adjust layer opacities.
  - **Atelier Rack:** Scrollable rack with one or two columns for **Studio Essentials** and **Traditional Portrait** (Zorn palette: *Yellow Ochre PY43, Venetian Red PR101, Titanium White PW6, Ivory Black PBk9*, plus *Burnt Umber PBr7*), with Curator's Dossiers via **Info** and guided drills (**Get to know your blue** and **Get to know your Zorn**). Each rack row has a sheen chip, a small sphere glyph whose highlight grows with gloss, between the pigment and **Info**. Tapping it opens a pen-sized menu of the six categories with their reflection strength and roughness, plus **Reset to default** when edited; a dot on the chip marks an edited pigment. Edits persist in local app settings and apply to the next dip. Pigment dossiers no longer carry a sheen control. The eight-channel profile is averaged from catalog recipes, then mass-weighted per painted pixel for wet and dry lighting.

The workbench uses charcoal panels, bronze framing and teal active states. Pigment chips show the built-in spectral colors. Brush cards keep the live load preview, percentage and Auto Flow control together.

## Color and simulation model

- **Kubelka-Munk optical engine:** Pigments use calibrated $K$ and $S$ anchor spectra; wet paint transfers conservatively between jars, palette, bristles, and canvas.
- **3D Impasto Relief & Studio Lighting:** Tracks wet + dry thickness, primed linen weave, central-difference surface normals, directional raking light, and wet-vs-satin Blinn-Phong specular sheen.
- **Layer Stratification:** `Dry Canvas` (`Ctrl+D`) locks wet paint into `dry_canvas` and 16-bit packed `dry_substrate` for non-bleed glazing.
- **Fluid Ink & Gravity:** Ink pools under dwell time (`pressure > 0.56`), and GPU Gravity runs mass-conserving directional flow across wet paint.

## Painting workflows

The executable embeds the [workflow registry](src/workflows.rs). The [painting guide](docs/PAINTING_GUIDE.md) is embedded too and covers technique for any subject. The portrait guide groups actions, tools and review questions into three checkpoints. The [CLI](docs/RECORDING_FORMAT.md#traditional-painting-workflows) exposes this guidance in readable and JSON forms. A checkpoint in this guide is a point for visual review. Saving a project or recording requires a separate operation.

## Updates

Studio checks GitHub Releases on a background thread after the desktop window presents its first frame. A newer version adds **Update available** to the toolbar. Its dialog lists the changes, warns when the new version cannot open current paintings, and offers **Update and restart** or **Later**. Commands, headless sessions, benchmarks and source builds never check.

The download is unpacked beside the program and used only after its signature, size and SHA-256 pass. After the usual unsaved-painting prompt the window closes, the files are swapped and the new version starts with the saved painting. The old process waits until the new window has presented a frame, and otherwise restores the previous files and reopens. Paintings in the program folder are never replaced. See [Releasing](docs/RELEASING.md).

## Pigment Studio Pocket

Pocket is separately served from crates/pigment-web/pocket. Enable the pocket Cargo feature only for its own WASM output. It starts with a clean round brush, fixed lighting, a portrait canvas and a 32 MiB undo target. The shared painter still allocates its internal palette. Pocket exposes no palette or jar controls. Default Studio builds remain separate.

## Browser prototype

`crates/pigment-web` is an experiment beside the desktop app. One page paints on a 1024 × 1024 canvas through WebGPU with the six oil brushes, eight pigments, the wet mixing palette, 64 custom jars, a light pad, pen pressure, undo, dry and clear. It saves 8-bit PNGs with or without the linen and Windows v3 stroke recordings. A 512 px option lowers memory use. Both sizes request eight storage bindings. A standalone portfolio plays video on demand and displays two downloadable sprite sheets without WebGPU. Separate demonstration tabs paint original studies and allow takeover. Completed edits can be restored from same-tab session storage. It compiles the desktop's stroke, pigment and GPU files and uses the same `paint.wgsl`. The page follows the desktop workspace: menu bar, toolbar, canvas with the light rail, Atelier Rack and paint column. Below 1,180 px the dock uses the same Paint and Pigments tabs. Menus list only what the page can do. The palette and the canvas are two HTML canvases that show parts of one atlas. Brush cards show each brush's load and color, sampled after every stroke. It has no layers, project files or animation yet. Pointer events replace the Win32 pen input, with the same pressure thresholds.

## Roadmap

See [ROADMAP.md](ROADMAP.md) for long-term directions and [TASKS.md](TASKS.md) for completed milestones and remaining hardware tablet checks.

## Paint-carried sheen

Paint stores mass-weighted reflection strength and roughness alongside its eight pigment masses. Loading, pickup, deposition, custom jars, Auto Flow, gravity, drying and undo carry these values with the same transfer operations. Catalog edits change future dips; existing paint keeps its material. Wet and dry paint display the same chosen sheen; Dry only locks transfer. Native saves use PIGMENT3 and require fresh saves; older project layouts are rejected.

## Studio environment renderer

A complete fixed box-room radiance environment contains cool window light, warm ceiling softboxes, darker walls and a wood floor. Six GGX-prefiltered roughness levels are generated once during initialization and cached. Display uses bilinear, wrapping environment sampling with interpolation between roughness levels, perspective view rays, filtered material normals and Fresnel reflection. Both conventional and neural modes share GGX; the neural model makes bounded material adjustments. Reflection only in Studio Light isolates specular illumination, and notes record this debug state. Paint storage, transfer and drying continue to preserve their material properties.

## Agent material loading

Agent mixing and dip/load events accept an explicit material preset or bounded reflection-strength/roughness values independently of pigment recipe. The material belongs to incoming paint; brush mixtures and Auto Flow keep the existing mass/transfer rules. Presets resolve to numeric values on input and serialize numerically for replay. Desktop rack dips also record resolved material values.

### Finish of layered paint

The renderer and material maps use the visible finish of the wet film over the cured surface. The wet film's coverage estimates how much it hides ideal black and white substrates using the middle Kubelka–Munk spectral band. Opaque paint supplies its own finish and glazes retain some of the underlying finish. Dry stores the composed finish in the dry pixel's two reserved floats while retaining the accumulated pigment and material totals. Existing PIGMENT3 files fall back to their stored dry mixture until new paint is dried. Wet paint and brush mixing continue to use mass-weighted material.

### Shareable interactive paintings

HTML exports bundle the visible canvas's albedo, OpenGL normal, roughness and specular maps with the offline browser renderer. The export snapshots the starting tilt and light direction. Browser reflections use a procedural studio environment and material maps, so the viewer can relight the panel independently of the Studio session.

Animated GIF export uses the same surface shading as the canvas and fits the projected painting across the whole loop. The GPU samples at export size and restores the displayed output within the same submission. Projection, shared palette generation, and GIF encoding run on a worker after readback.

Native project metadata stores the canvas tilt and Neural Gloss choice together with the lighting. Projects saved before those values were recorded open flat and use the desktop launch default for Neural Gloss.
