# Pigment Studio

See [Procedural painting](docs/PROCEDURAL_PAINTING.md) for seven seeded oil tools, save_recipe, load_recipe and reusable layered paint_recipe events. Use `guide PROCEDURAL_PAINTING.md` from Studio.

Pigment Studio is a native Windows workbench for GPU-simulated wet oil painting. Powered by 31-band spectral Kubelka-Munk mixing and 3D impasto relief lighting in Direct3D 12 WGSL compute shaders, it models how pigments absorb and scatter light, how brushes pick up and lay down paint, and how wet brushwork glazes over dried layers.

## Download and paint

Get the Windows x64 ZIP from [GitHub Releases](https://github.com/becool3000/PigmentStudio/releases). Extract it and run `pigment-studio-ink.exe`. You need a Windows PC with a Direct3D 12-capable GPU. A mouse works, and Windows Ink (`WM_POINTER`) provides sub-pixel pressure input for compatible pen tablets.

When a new version is out, **Update available** appears in the toolbar. Choose **Update and restart** when you are ready. Studio checks GitHub when its window opens and sends nothing about you or your paintings. Versions up to 0.5.0 cannot update themselves, so download the next one by hand. Keep Studio in a folder you can write to, not Program Files.

Use **File → Open Recent** to reopen one of the last ten paintings you opened or saved. Studio remembers the list between launches.

Use **File → Share Painting → Interactive Painting (HTML)** to share a painting as one offline file. Recipients can open it in a WebGL 2 browser, tilt it under the light, and switch to a reflection-only view.

Drag the **Light** pad below **Canvas tilt** to position the studio light. Move toward the center for higher light or the rim for lower light.

Use **File → Share Painting → Animated GIF** to preview the painting at the selected export size. Pause and drag the frame slider to inspect highlights, adjust the loop duration, or switch to **Reflection only**. Studio renders the preview before reducing colors to a shared GIF palette, so gradients may show banding in the file.

- **Orbit light** defaults to one clockwise turn in 16 seconds, 8° from overhead (82° elevation). Reduce **Orbit radius** for a tighter circle, or set it to 18° for the earlier orbit. Adjust the direction offset to choose where the light starts. Check **Counterclockwise** to reverse it.
- **Sweep light** keeps the view fixed and moves the light across an adjustable arc at the current elevation. The default is 60° of travel in 9.6 seconds.
- **Tilt canvas** moves the painting diagonally under fixed lighting. It defaults to 9° of travel per axis over 9.6 seconds.

The two light modes keep room reflections fixed. The controls in the export dialog leave the project's lighting and tilt unchanged. **Reset motion** restores timing and motion settings while keeping the selected mode, resolution and reflection view.

Use **File → Export Assets** for height and normal maps, game engine texture sets, or custom jar palettes. Studio suggests export filenames based on the saved project name.

- **Atelier Rack & Custom Jars:** Tap a jar tile in the Atelier Rack to load a brush, mix directly on the palette, and use **Fill Jar** to save palette or canvas mixtures into up to 64 custom jars.
- **All 6 Swept Brushes at 280–450 FPS in 4K UHD:** Paint with **Round, Flat, Filbert, Fan, Palette Knife, and Soft Mop** (up to `300 px` diameter), plus **Ink Pen** and **Charcoal** on the Sketch layer. Resize on the fly with `[` and `]` and a live zoom-scaled cursor ring.
- **Jackson Pollock Splatter / Sling & GPU Gravity:** Whip ballistic splatters with 5 one-click presets (*Pollock Whip*, *Fine Mist*, *Heavy Enamel*, *Dry Flick*, *Matrix Plow*) and toggle real-time mass-conserving **Gravity & Viscosity** drips.
- **Custom Canvases up to 4K UHD (`128 × 128` to `4096 × 4096`):** Create a blank canvas via `File → New Painting…`, load the built-in **1024×1024** or **4K UHD Mixing Matrix (`3840 × 2160`)** under `File → Open Demo`, and monitor real-time performance with the **⚡ FPS** viewport HUD.
- **3-Layer Stack & Exports:** Paint across **Reference → Sketch → Paint** layers, cure wet paint with **Dry Canvas (`Ctrl+D`)**, enable **Seamless Tiling (`T`)**, undo up to **64 steps (`Ctrl+Z`)**, save/load `.pigment` projects, and export **Color, Transparent, Albedo, Height, Normal, Roughness, and Specular** PNGs or `.gpl`/JSON palettes.
- **Pinned Diagnostic Notes:** Use the Note tool (`N`) to pin spots and capture GPU pigment diagnostics (inspired by [Klad](https://github.com/klad-app/klad) and conversations with its creator, Quantum Whisker).

## Glass plates and animation

Open **Glass plates** and choose **Add plate** to lay a clear sheet over your painting. Put the background on the board and everything that moves on plates above it. Plates can be hidden, reordered and slid without repainting anything.

The strip below the canvas turns plates into a film:

- **+ Copy** and **+ Empty** add drawings, **Hold** sets how long each one stays, and **Onion** outlines its neighbors.
- **In-betweens** paints the drawings between two poses. Make the second pose from a copy of the first with **Move stroke**.
- The camera button lets you drag and zoom the picture at any frame. Give plates a **Distance** for depth.
- **File → Share Painting → Film** saves a GIF, an MP4 or numbered PNG images.

Glass plates support up to 4,194,304 canvas pixels. Charcoal stays on the board. Board ink stays fixed in front of the film. See [animation tools](docs/AGENT_TOOLS.md#animation-production-tools) for scene planning, flicker checks, animated lighting and transparent PNG export. Versions before 0.7.0 can't open paintings with plates.

## Built-in painting guidance

From the folder containing the Windows executable, an artist or agent can read the bundled painting guidance without a repository, separate skill install or GPU initialization.

```powershell
.\pigment-studio-ink.exe guide
.\pigment-studio-ink.exe mix "#c89878" "#3a4a60"
.\pigment-studio-ink.exe workflows list --json
.\pigment-studio-ink.exe workflows describe portrait --json
```

`guide` covers brushes, layering, blending, light and common fixes for any subject. `mix` finds pigment recipes for screen colors. Omit `--json` for readable instructions. These commands return guidance. Use the [painting and recording commands](docs/RECORDING_FORMAT.md) to apply strokes and capture progress. The [workflow roadmap](ROADMAP.md#bundled-painting-workflows) covers proposed automation and additional disciplines.

### The `/pigment` skill

The `/pigment` skill teaches Claude Code to paint with Studio. Choose **Help → Add /pigment to Claude Code**, or run:

```powershell
.\pigment-studio-ink.exe skill install
```

Then start a new Claude Code session and type `/pigment` followed by what to paint. The skill needs Python 3.

Studio puts the skill in `~/.claude/skills/pigment` (or under `CLAUDE_CONFIG_DIR`) and records its own location there. It refreshes the skill after an update, but never changes files you edited. To replace those, add `--replace`; your copies stay beside the new files. Delete the folder to remove the skill.

The source is in [`.claude/skills/pigment`](.claude/skills/pigment/SKILL.md) and works automatically inside this repository. Its [helper](.claude/skills/pigment/scripts/studio.py) keeps one headless session open between shell commands, because the first start on a computer can take a while.

## Build from source

Install Rust with the Windows MSVC toolchain and the Visual Studio C++ build tools. If you cannot install those, see [Building without Visual Studio](TESTING.md#building-without-visual-studio). From the repository root:

```powershell
cargo run --release --locked
cargo test --locked -- --test-threads=1
cargo run --release --locked -- --benchmark --benchmark-size 3840x2160
```

For headless production, see [Batch production](docs/BATCH_PRODUCTION.md). Use `bulk_apply` for long wet passes and `--production queue.json` for independent recorded assets with pause, resume and progress reporting.

The DX12 tests require a compatible GPU. Close any running copy of Pigment Studio before building. See [TESTING.md](TESTING.md) for all benchmark flags and interactive tablet checks, and [docs/RECORDING_FORMAT.md](docs/RECORDING_FORMAT.md) for `--render`, `--batch`, and `--serve` headless automation.

## Workspace & License

- **Desktop App (`pigment-studio-ink`):** Licensed under [GNU GPL version 3 only](LICENSE).
- **Browser prototype (`crates/pigment-web`):** GPL version 3 only. See [Browser prototype](TESTING.md#browser-prototype).
- **Engine & Blender Bridge (`crates/pigment-engine`, `crates/pigment-blender`):** Licensed under MIT.

Third-party dependencies and bundled fonts keep their own licenses. Official binary releases include third-party notices.

## Contribute

Bug reports, Windows tablet testing and ideas are welcome. The project does not accept code contributions. The current build uses Direct3D 12 and Win32 pointer input. See [CONTRIBUTING.md](CONTRIBUTING.md), [DESIGN.md](DESIGN.md), and [CONVENTIONS.md](CONVENTIONS.md).

### Metal preview

Enable **3D Impasto & Studio Light → Enable 3D Relief** and choose **Gold** or **Silver** in **Metal preview**. Tilt the canvas to compare reflections. The preview uses the surface relief and roughness of all painted areas. Choose **Off** to return to the pigment colors. A canvas PNG captures the displayed result. The preview is temporary and adds no metallic pigment to brushes, saved projects, texture maps or the interactive HTML viewer.

The renderer integrates bare-metal conductor Fresnel reflectance over 31 wavelengths under D65 using Johnson and Christy’s optical constants for [gold](https://refractiveindex.info/?shelf=main&book=Au&page=Johnson) and [silver](https://refractiveindex.info/?shelf=main&book=Ag&page=Johnson). These measurements describe solid metal in air. Suspended flakes and binder effects are outside this preview.

### Painting with metals

Under **Atelier Rack → Metallic & Interference**, click **Gold** or **Silver** to dip the current brush. A metal dip enables lighting and turns off the whole-canvas Metal preview. Wipe the brush and turn off Auto Flow before making equal-dose mixtures. Dip once in each metal for pale gold, or once in gold and once in cadmium red for a warm metallic red. Auto Flow replenishes from the latest dip. To feed a custom mixture, sample it into a jar and dip from that jar.

Gold and silver travel as separate mass fractions alongside the eight pigment channels. Their estimated base colors use yellow and sienna for gold, white and black for silver. The lighting model blends the two conductor responses and the ordinary paint response by concentration. The dry surface retains its visible metallic fractions. Project files and recordings preserve metallic paint in this build. Earlier builds cannot interpret these new materials. Dedicated metallic texture maps and HTML metallic shading are future work.

Paint a horizontal gold stroke and a vertical one, then move the light or tilt the canvas. The metal reflects through a field of tiny facets aligned with the direction of travel. A fresh stroke can realign wet metallic paint. Drying fixes the visible direction, so another layer can cross it. The effect is automatic on loaded metallic paints. The whole-canvas preview remains a smooth-metal comparison.

Turn on **Neural Gloss** to soften the individual glints in brushed gold and silver. A small network estimates how a cluster of flakes catches direct light along and across the stroke. Studio blends that estimate with the individual flakes so some sparkle remains. Toggle it off to compare under the same light. The model uses simulated facets and has no effect on pigment mixing or paint transfer.

The facets are procedural samples anchored to canvas pixels. They approximate microscopic flakes with a fixed distribution of slopes. Old paintings without direction data start with unoriented grain. The chosen orientation stays with the surface, so gravity moves the metallic concentration without carrying the stroke direction along with it.
