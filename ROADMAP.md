# Pigment Studio roadmap

Pigment Studio is a physical oil painting workbench for artists and agents. The next goal is to carry the same brushwork from an individual painting into a collection of game assets or an animated scene.

[Design](DESIGN.md) describes the current app. [Current tasks](TASKS.md) tracks work and validation. The [changelog](CHANGELOG.md) covers earlier versions. The scope and version numbers below are proposals, with no release dates or pricing commitments.

## Editions

- **Web Studio** lets visitors try the paint, watch a real agent recording and take their work to Windows.
- **Windows Community** is the free, open-source workbench for painting by hand, developing techniques and running local agents. Preserve features already released to Community.
- **Steam Pro** is a proposed paid Windows edition for teams and solo creators who repeatedly produce, revise and deliver assets and animations. Test its value by measuring time saved on real projects.

| Capability | Web Studio | Windows Community | Steam Pro candidate |
| --- | --- | --- | --- |
| Oil painting | Six brushes, eight pigments, pressure, dips, depletion, wiping, wet palette, custom jars, drying and undo | Full rack, individual brush controls and material studies | Same physical engine and Community tools |
| Workspace | 1024 × 1024 target, simple light and relief controls, zoom, pan and fit | Full desktop workspace, layers, references, tiling and larger canvases | Reusable project and art direction settings |
| Save and continue | Recovery, opaque or transparent PNG, portable stroke recording for desktop | Editable `.pigment` projects, recordings and recovery | Project-wide checkpoints and asset revisions |
| Agents | Guided playback of selected recordings | Local CLI, `--serve`, live attachment, inspection, recipes and guides | Coordinate jobs, share art direction and regenerate selected outputs |
| Game assets | Gallery with playable examples and export previews | Transparent PNGs, seamless textures, material maps and resumable batch rendering | Collections, sprite atlases, multiple resolutions and engine import checks |
| Animation | Watch finished loops and their painting stages | Glass plates, editable poses, in-betweens, streaming and film exports | Pose libraries, consistency checks and repeatable multi-shot delivery |

### What stays shared

Keep one repository and develop on `main`. Preserve the same 31-band Kubelka-Munk mixing, pigment conservation, brush transfer and responsive pen input wherever a tool is available. A partial dip, a dirty brush and the last dry streak of a depleted load should matter equally to an artist and an agent.

Move common rules out of `src/main.rs` and the browser's `painter.rs` incrementally. Start with jar sampling and cancellation, then brush service, stroke completion, load reconciliation, dry, clear and undo. Use the same operations for manual input, recordings and agent commands. Track platform support by painting capability. Keep pointer handling, presentation, storage and process management local to each platform. Retain the browser's hand-matched HTML controls and the desktop's egui workspace.

## Proposed milestones

| Version | Focus | Demonstration or acceptance check |
| --- | --- | --- |
| **0.7.5** | Protect artwork, share tool behavior and simplify the browser demo | Paint, sample a jar, recover after interruption and continue the same painting on Windows. Compare a shared recording on DX12 and WebGPU. |
| **0.7.6** | Physical brush handling for agents | Paint *Last Train Home II* with ultramarine added to the original four pigments. Compare clean and partially loaded brushes on the same five-pigment study. |
| **0.7.7** | Portable headless rendering and macOS feasibility | Run a real `--serve` painting on Apple hardware with Metal, reopen its recording on Windows and document any differences or blockers. |
| **0.7.8** | Game asset collections and consistent art direction | Produce *The Alchemist's Workshop* inventory and *The Painted Forest* tiles. Rebuild one asset without changing approved neighbors. |
| **0.7.9** | Animation production | Animate *Last Train Home III* and an eight-frame *Little Fox* run. Inspect the loop seam, resume an interrupted render and import the sprite sheet into a game. |
| **0.8.0** | Community production milestone and Steam Pro evaluation | Build a small playable game with all visuals painted in Studio. Publish the Community workflow and identify which extra production tools saved enough work to justify Pro. |

### 0.7.5 — Browser launch sequence

1. **Protect the current painting.** Isolate the speed test from live art and history. Make one pen gesture fill at most one jar. Reject stale GPU answers after cancellation, clear or undo. Test coalesced input, palm rejection, switching back to touch and pressure on the palette. Make captures wait for the requested revision. Keep queued paint safe if presentation fails.
2. **Automate comparisons.** Build one command that replays the same small recordings on both platforms. Cover taps, all six brushes, wet pickup, brush changes, empty and dry samples, jar reuse, clear and undo. Start with a maximum channel difference of 1/255 on the reference GPU. Separately check pigment masses, brush loads, jar contents and undo state. Track input latency with the [120 Hz desktop benchmark](TESTING.md#performance-benchmark) and [browser speed test](TESTING.md#browser-prototype).
3. **Fit common hardware.** Test a shared eight-storage-buffer shader configuration that omits unused ink-flow and paint-gravity scratch buffers. Budget undo by bytes and evict corresponding CPU and GPU history together. At 1024 × 1024 the current wet atlas uses 80 MiB and the six large browser buffers together use 224 MiB (previously 296 MiB) before undo and display textures. Check total allocation as well as binding limits. Offer a smaller canvas on memory-limited devices. Test recovery after device loss, real pen and touch input, integrated graphics, Chrome, Edge, Firefox and Safari before broad promotion.
4. **Make the first visit useful.** Offer **Paint something**, **Watch an agent paint** and **Explore game assets**. Let visitors pause or change replay speed without replacing their own work. Show the pigments, brushstrokes and finished result. Offer **Download Windows Community** alongside an export that preserves the visitor's strokes. Verify that the desktop can reopen it before advertising the handoff.

5. **Portfolio and animation showcase.** Present films and timelapses on demand outside the painting tab. Include reusable sprite loops, frame stepping and individual transparent sheets. Keep live painting studies accessible alongside the previews.

Keep the initial page small. Defer the full rack, metallic controls, advanced layers, gravity, 4K canvases, animation editing and production exports. Keep filesystem automation, the command line, full agent sessions, batch jobs and long video exports in native applications. Revisit browser agent control only if users need more than playback. Require explicit attachment, bounded commands, separate permission to share artwork and a visible disconnect control.

### 0.7.6–0.7.7 — Brushwork and portability

Teach agents to dip, mix on the wet palette, carry paint into the next mark, partially wipe and reload. Compare traditional, alla prima, impressionist and precise approaches with repeatable production passes and hand-finished variations. Start with the [bundled workflows](#bundled-painting-workflows) and `/pigment`. Add engine controls when a study exposes a missing operation.

Prioritize Windows headless production alongside the Windows painting workspace. Test a small macOS command-line build before committing to a full Mac interface. Exercise shader compilation, JSON strokes, PNG output, batch execution and the same guides for Claude Code, Codex and Gemini. Investigate Linux headless rendering and container GPU access alongside that work. Decide on a Mac desktop application after testing hardware, demand and maintenance cost.

### 0.7.8–0.8.0 — Game assets, animation and agent production

Studio supports transparent and material map exports, seamless tiling, dry underlayer import, built-in palette export, JSON recordings, batch rendering and persistent agent sessions. See the [CLI reference](docs/RECORDING_FORMAT.md) for inspection, stroke editing and render commands.

- **Art direction.** Save approved examples, allowed pigments, lighting, edge treatment, brush loading and drying choices together. Test whether a new session can match an existing set.
- **Game assets.** Extend [batch production](docs/BATCH_PRODUCTION.md) with an asset manifest, stable names, incremental rebuilds, atlas padding and bleeding. Inspect transparency, tile seams, normals, height, roughness and specular maps in the target engine.
- **Animation.** Build on [production animation](docs/PRODUCTION_ANIMATION.md). Test onion skinning, reusable poses, stroke correspondence, flicker detection, loop checks and sprite sheet delivery.
- **Headless jobs.** Schedule independent assets within GPU memory limits. Keep dependent wet passes in order. Check cancellation, resume, output verification and elapsed time against today's Community workflow.
- **Edition review.** Use the playable game to decide what belongs in Community and which new production conveniences merit a paid edition. Resolve distribution and licensing before a Steam release.

### Other production candidates

- Extend palette export to custom jars and saved swatches.
- Explore desktop stroke selection, hit testing, transform controls and incremental replay using the existing recording edits. This remains deferred.

## Bundled painting workflows

**Available today.** Studio ships a [painting guide](docs/PAINTING_GUIDE.md), an any-subject workflow, a layered portrait workflow and a traditional portrait guide with three checkpoints. Agents can [discover it from the executable](docs/RECORDING_FORMAT.md#traditional-painting-workflows) in text or JSON. The agent chooses strokes, runs tools and reviews the results. Listing or describing a workflow does not change the canvas.

**Product direction.** Ship the official techniques inside Studio so artists and agents can find them on a standalone installation. Use one registry for the workbench and agent interfaces. Keep the technique available across agent providers and version it with the Studio tools it uses.

### First proposal — layered portrait

Extend the existing portrait guide. Use the experience from *Inheritance* and *Manus* to support both reference studies and construction from first principles. Respect the artist's choice of permitted references throughout the session.

1. **Browse and plan.** Show the discipline, workflow version, materials, prerequisites and expected stages. Let the artist or agent adapt, repeat or skip stages and see progress in Studio.
2. **Draw and review.** Check gesture, proportions, silhouette, negative space and overlaps before committing paint. For hands, trace each digit from base to tip and review joint angles. A digit count alone cannot establish a plausible pose.
3. **Build form.** Group values in a monochrome study, block in local color and blend wet passages selectively. Suggest pigment mixtures, brushes and load settings. Compare the thumbnail with the intended lighting before adding detail.
4. **Layer and finish.** Test thin paint on a dry swatch, compare it with the underlying values and adjust load or transfer. Preserve drying as an explicit action. Follow with selective scumbling, fine details and impasto where appropriate.
5. **Record and share.** Save named stages with a preview, recording position, workflow version, palette and review notes. Offer editable project snapshots, a complete native recording, a comparison viewer and a painting timelapse. Let artists choose snapshot frequency to manage disk use.

### Execution and recovery

- Expose the same stage instructions, tools and review questions in the library and machine-readable discovery. Validate parameters against available Studio commands. Keep artistic judgments and corrections visible to the artist.
- Bound memory use during long sessions and large canvas readbacks. Preserve the last complete checkpoint on failure. Resume from it without duplicating paint, losing corrections or mixing discarded attempts into the timelapse.
- Validate on a standalone installation with an agent that has no repository or external skill files. Interrupt a long portrait, resume it and compare the final image with a fresh replay on the same build and GPU. Check that every named stage matches its recording position and the movie follows those stages.

### Expanding the library

Next candidates are **alla prima still life** and **atmospheric landscape**. Keep the former wet through the main session and organize the latter around depth, light and edge control. Share reusable lessons on drawing, grounds, value and color studies, wet blending, glazing, scumbling and knife work. Extend coverage to figures, flowers, animals, marine scenes, drapery and material studies as artists review examples.

## Workbench and material studies

Studio already supports variable canvas sizes, spectral mixing, a wet palette, six oil tools, impasto relief, studio lighting and glazing over a dry substrate. See [DESIGN.md](DESIGN.md) for the current workbench.

- Explore adjustable bristle density and stiffness for Filbert and Fan, and refine dry-brush drag at low loads.
- Investigate semi-dry tackiness and partial lifting between wet and fully dry paint.
- Make thin-film application easier to repeat across brush sizes and show how much of the underlying paint remains visible.

## Color science, educational sandbox & "The Paint Store"

- **Aladdin's Cave of Paint:** Maintain the core design focus of placing artists in an infinite, authentic paint store where they can freely test rare, astronomical, and historic pigments (from natural lapis lazuli and genuine cinnabar vermilion to marine squid ink sepia and 24K gold leaf) without cost or safety limitations.
- **Museum of Curiosities & Curator's Guides:** Expand the dossier library with interactive spectral absorption graphs, historical trade routes, optical mixing challenges, and manufacturer comparisons.
- Explore restoring undo history across sessions alongside the paint state and recording already saved in `.pigment` projects.
- High-resolution export (2K/4K tile rendering) with embedded sRGB / Display P3 color profiles.

## Immersive 3D Atelier Studio (Long-Term Vision)

- Model a physical north-light painter's loft in 3D.
- Enable camera rotation/pivots: turning to the easel presents the primary canvas; turning to the taboret presents the mixing palette; turning to the mahogany paint cabinet opens the physical drawer slides and reveals tactile jar racks.
