# Pigment Studio roadmap

[Current tasks](TASKS.md) tracks active work and validation. The proposals below are candidates for development.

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

## Game-dev, Asset Pipeline & Agent Interoperability

Studio supports transparent and material map exports, seamless tiling, dry underlayer import, built-in palette export, JSON recordings, batch rendering and persistent agent sessions. See the [CLI reference](docs/RECORDING_FORMAT.md) for inspection, stroke editing and render commands.

- Extend palette export to custom jars and saved swatches.
- Explore desktop stroke selection, hit testing, transform controls and incremental replay using the existing recording edits. This remains deferred.

## Immersive 3D Atelier Studio (Long-Term Vision)

- Model a physical north-light painter's loft in 3D.
- Enable camera rotation/pivots: turning to the easel presents the primary canvas; turning to the taboret presents the mixing palette; turning to the mahogany paint cabinet opens the physical drawer slides and reveals tactile jar racks.
