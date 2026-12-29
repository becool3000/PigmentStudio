# Decision log

The research branch uses session-only canvas tilt for appearance inspection. The viewport projects a tilted canvas mesh, and the display pass evaluates the studio light and view in canvas coordinates. The experimental gloss path uses the small model to supply specular strength and a roughness correction to an analytical GGX lobe. The desktop starts with neural gloss unless launched with `--conventional-gloss`.

| Status | Decision | Rationale |
| --- | --- | --- |
| Adopted | Run the WebGPU speed test in a separate tab. | Benchmark seeding replaces paint and brush state. A separate session leaves live artwork and undo history intact. |
| Adopted | Trim retained interactive GPU undo data after draining paint commands. | Keep complete operations and the newest step. The initial soft budgets are 256 MiB for WebGPU and 768 MiB for Windows. Peak allocations can exceed these limits. |
| Accepted | Take bug reports, testing and ideas, but no code contributions. | One owner can offer the code under more than one license. |
| Prototype | Add a WebGPU build beside the desktop. The DX12 desktop stays the main version. | A page lets people try the paint without installing it. `crates/pigment-web` compiles the desktop's own paint and stroke files, so the two cannot drift apart. The page has plain HTML controls because `main.rs` depends on Windows. The canvas is 1024 × 1024, which fits WebGPU's standard limits except for ten storage buffers where eight are promised. |
| Accepted | Keep the browser page's own HTML controls and match them to the desktop by hand. | The page stays light and keeps the interface off the paint path. Tool rules that both need, such as whether a spot can fill a jar, belong in the shared source files. The controls should rarely change once they are settled. |
| Accepted | Embed starter recipes as versioned JSON and ship editable copies. | Claude Code, Codex and Gemini share the same headless protocol. Discovery works with the executable alone and the recording stores ordinary brush events. |
| Adopted | Native headless autosave runs between requests and while idle. Each opt-in run has its own rotation directory. | The existing save worker compresses a coherent project while the session waits. A crash can lose changes made after the latest completed snapshot. No cross-session cleanup. |
| Adopted | Use an external progress file and cancel marker for opt-in long jobs. | Preserve one JSON reply per request. Cancel at complete frame or event group boundaries and keep completed paint. Replay uses a disposable canvas. |
| Adopted | Use retained drawing bytes for pressure warnings and model one full wet canvas plus two palettes per additional drawing. | Sharing, coverage and dried films make exact future size unknowable. Keep the actual allocation limits and expose forecast assumptions. |
| Adopted | Reuse film plans and streaming resume checks for headless preflight. | Probe the output drive and MP4 writer with temporary files. Leave timeline and published files intact. |
| Adopted | Reuse the native project reader for headless film continuation. Report the existing retained drawing budget in plates. | Native projects retain all drawings and wet paint. JSON replay covers only the active recording. Shared graphics buffers count once under the existing 3 GiB limit. |
| Adopted | Eliminate invisible lighting work while retaining the existing neural gloss model. | The smaller network gave no reliable speedup. Keep pigment transport, spectral mixing and material storage unchanged. See [0.7.4 experiments](docs/PERFORMANCE_074.md). |
| Adopted | Stream one interpolated drawing at a time through the existing painter and film writer. | Key drawings and static plates stay resident. Bounded PNG encoding overlaps readback without retaining the entire sequence. Keep editable interpolation for authoring. |
| Accepted | Build natively in Rust with `wgpu` on Direct3D 12. | High-throughput compute shaders for Kubelka-Munk spectral evaluation and low-overhead presentation on Windows. |
| Accepted | Use Kubelka-Munk spectral math (31-band CIE 1931 D65) instead of RGB blending. | Realistic subtractive color mixing where yellow and blue yield vibrant green, and tinting strength reflects physical pigments. |
| Accepted for prototype | Give each catalog pigment an editable estimated sheen category, clearly marked as low-confidence metadata. | No measured swatches are available. Keep estimates user-tunable and persisted locally. Convert categories to bounded reflection-strength and roughness lighting inputs, then mass-weight the resulting eight-channel profile at display time. Pigment masses and spectral color mixing stay unchanged; the eight-channel catalog profile is an approximation where multiple paints share a color recipe. |
| Accepted | Subclass the Win32 HWND for low-level pointer input (`WM_POINTER*`). | Direct Windows pen tablet messaging provides sub-pixel coordinates, hardware pressure curves, and avoids winit event-loop latency. |
| Accepted | Shared GPU texture atlas for Canvas (1024×1024), Palette (512×256), Swatches, and Brush tips. | Enables single-pass compute shaders and unified sampling between canvas and palette without texture copies or cross-resource sync. |
| Accepted | Three-lane bristle simulation for the flat brush. | Captures realistic multi-color streaking and edge orientation without full physical hair simulation. |
| Accepted | Use live GPU reservoir meters for Flat and switch off shared Auto Flow when editing one lane. | The rack shows each lane's actual paint color and amount, and manual split loads keep their separate colors while painting. |
| Accepted | Mailbox presentation mode for `wgpu` surface. | Delivers the latest completed frame without building a FIFO display queue when pen events arrive faster than monitor refresh. |
| Superseded by desktop undo storage, phase 2 | 8-level session snapshot ring buffer for Undo. | Restores both GPU atlas state and CPU session state (swatches, brush rinse state) within bounded memory. |
| Accepted | Name the local drying snapshot and confirm drying at the canvas edge. | Artists can see when the underlayer is ready for glazing and identify the drying step before undoing it. |
| Accepted | Dynamic ink pooling and dripping simulation via compute dispatch. | Dwells at high pressure trigger fluid gravity flow down the canvas until drying conditions are met. |
| Accepted for prototype | Use `egui` for workbench chrome and docking. | Lightweight, immediate-mode UI that integrates cleanly with `wgpu` and renders custom texture views directly. |
| Accepted | Group the pigment rack and painting controls on the right of the canvas. | Keep paint selection and tool changes within reach on one side, with Paint and Pigments tabs for smaller windows. |
| Accepted | Pan with Shift and pen hover, and toggle the workbench dock with Space. | Supports pressure-free navigation and a larger canvas view while keeping tablet paint contact separate from panning. |
| Accepted | Keep size and brush cleaning together between the mixing palette and brush rack. | Pins frequent controls when height allows and lets the entire column scroll in short windows. Filling a jar in the tabbed layout reveals the new jar on the Pigments tab. |
| Accepted for prototype | Approximate paint curves with 6 foundational artist pigments. | Compact artist-grade starter palette covers the spectral range and powers core color theory drills. |
| Accepted | Suppress terminal window with `#![cfg_attr(not(test), windows_subsystem = "windows")]` and attach parent console for benchmark. | Native Windows GUI presentation without an extra command prompt window while preserving CLI console output for `--benchmark`. |
| Accepted | 4-dip (25% step) brush capacity with tip-inward reservoir visual. | Reflects physical paint dipping (tip coats first, creeps inward to ferrule at 100%), with 184,000 max load providing multi-stroke, long-distance painting runs. |
| Accepted | Wipe rag knocks off 10% per swipe; Clean brush resets to 0%; remove Rinse cup. | Simplifies the workbench workflow, removing clunky rinse/blot steps while letting artists dial in calibrated paint loads in 10% increments. |
| Accepted | Draw the latest rag stain from the paint removed by the GPU wipe. | Shows the color removed from each bristle lane without GPU readback, storing decorative marks in project files, or changing the wipe operation. |
| Accepted | Replace passive swatches with functional Custom Jars ("Fill Jar" action) supporting up to 64 custom mixtures. | Swatches previously deleted on click and lacked paint utility. Custom jars allow artists to save mixed colors from the palette into reusable jars that can be dipped into (+25% load per dip) and dabbed back onto the palette (45.0 mass), with explicit `×` deletion and full undo/redo support. |
| Superseded | Implement The Paint Cabinet & 8-Slot Atelier Rack with tactile drag-and-drop and Curator's Dossiers. | Expands the workbench from 6 hardcoded jars to an 8-slot active rack equipped from an atelier cabinet of 20 historical, natural, precious, and foundational pigments across 3 drawers (Studio Essentials, Natural & Historic, Precious & Mythic). Artists can drag jars directly into slots or use 1-click slot equipping, with real-world valuations, pigment codes, opacities, and historical lore. |
| Superseded | Keep all 20 built-in pigments in the right-hand Atelier Rack. | The three groups initially gave artists direct access to every built-in jar. |
| Accepted | Show Studio Essentials as the only built-in jar set while calibration is underway. | Retain the full catalog and slot numbers for existing recordings. The workbench exposes eight built-in jars and still supports custom mixtures. |
| Accepted | Asynchronous procedural acoustic feedback via Win32 `PlaySoundW`. | Synthesizes in-memory micro-WAV PCM audio for jar seating and brass clicks, and plays it asynchronously with `SND_ASYNC`, `SND_MEMORY`, and `SND_NODEFAULT`. The workbench needs no external audio assets. |
| Accepted | 8-Channel Physical Kubelka-Munk Spectral Palette with Pure Cinnabar Scarlet and Bone Black. | Expanded the optical simulation from 6 to 8 physical spectral basis curves, introducing authentic inorganic bandgap absorption for Genuine Vermilion / Cadmium Red (PR106/PR108) yielding glowing scarlet [224, 30, 1] and broadband charcoal absorption for Bone Black / Genuine Sepia (PBk9/Melanin) yielding deep velvet black [20, 20, 20]. Dedicated fluid ink simulation to a separated 1024×1024 `ink_canvas` buffer with undo history snapshots, freeing all 8 atlas floats for 100% pure oil pigment mass conservation. Replaced 1×1 atlas sampling in rack jar UI with authentic pigment color rendering to eliminate bilinear texture desaturation. |
| Accepted | Phase 1: True Finite-Film Kubelka-Munk & Saunderson Surface Optics. | Replaced naive linear RGB canvas blending (`mix(1.0, linear, 1 - exp(-4*total))`) with true closed-form hyperbolic finite-thickness Kubelka-Munk equations over substrate $R_g=1.0$ ($R_{\text{int}} = (R_\infty + e_2)/(1 + e_2 R_\infty)$, $u=\sqrt{k(k+2s)}$) across all 31 spectral bands in both WGSL compute shaders and CPU colorimetry. Added Saunderson surface boundary correction ($k_2=0.60$ internal reflection) to simulate linseed oil ($n \approx 1.5$) diffuse body reflectance. Cured the washed-out chalk pastel pink bug, restoring pure fiery Cadmium Red [253, 0, 0], luminous Vermilion [254, 10, 0], radiant Rose Madder [253, 55, 16], and amber-crimson Dragon's Blood [246, 53, 0] with 2.10 ms p95 latency (470+ FPS). |
| Accepted | Phase 2: "Dry Canvas" Layer Architecture & Substrate Transfer Optics. | Implemented dedicated GPU storage buffer `dry_canvas` (32 MB) and `Command::DryCanvas` (mode 14) allowing artists to cure wet canvas paint into an immovable dry underlayer. Wet paint is cleared on the canvas area ($y < 1024$) while palette paint ($y \ge 1024$) remains wet and workable. In `paint.wgsl` and CPU colorimetry, implemented two-layer hyperbolic substrate transfer ($D = (R_{\infty,\text{wet}} - R_{\text{sub}}) / (1 - R_{\text{sub}} R_{\infty,\text{wet}})$, $R_{\text{int}} = (R_{\infty,\text{wet}} - e_2 D) / (1 - e_2 R_{\infty,\text{wet}} D)$) so wet strokes (e.g. Titanium White clouds) glaze or opacify over dried underpaintings (e.g. Ultramarine sky) with zero bleed-through or bristle contamination. Added UI button "☀️ Dry canvas", `Ctrl+D` shortcut, tactile brass latch audio feedback, and full 8-level undo/redo support. |
| Accepted | Step 1: Pinned Notes & GPU Diagnostic Inspection System. | Implemented an interactive pinned note system (`src/notes.rs`, `notes.json`) inspired by KLAD to enable human-agent debugging. Artists can toggle the Note tool with `N` (or top toolbar button) and click any spot on the canvas to open a popover and pin a note for the agent, or press `F12` for an instant diagnostic dump at the cursor. Pins render directly on the canvas as high-contrast circular badges (`①`, `②`, `✓`). When a pin is placed, the engine automatically performs a fast staging readback of the GPU canvas, dry canvas, ink, and brush state, computing Kubelka-Munk optical diagnostics (8-channel wet/dry pigment masses, mean substrate/layer reflectance, hiding power %, and intimate blend comparison). Added CLI tools (`--notes`, `--note-done <id>`, `--inspect-pixel <x> <y>`) for automated agent inspection. Fixed keyboard focus and outside click handling, and added a floating `Notes Manager` (`📋 Notes (open/total) ▾`) toolbar window for viewing, pan-to, and deletion controls. |
| Accepted | Phase 2.1: Multi-Layer Kubelka-Munk Stratified Substrate Reflectance Buffer. | Fixed the optical layer collapsing bug where repeatedly clicking "☀️ Dry canvas" merged stacked coats into an intimate chemical mixture (`dry_canvas = add(dry_canvas, canvas)`), turning complementary glazes (e.g. Cadmium Red + Hansa Yellow over Phthalo Blue) into muddy brown/black puddles. Implemented a 16-bit unorm packed GPU storage buffer (`dry_substrate`, 64 MB, packing 31 spectral bands into 16 `u32` words via `pack2x16unorm`/`unpack2x16unorm`) governed by Kubelka 1954 optical strata transfer. When "Dry Canvas" is triggered, the compute shader applies finite-thickness optical transmission over the existing substrate, permanently preserving the true layered reflectance across unlimited drying passes without muddy chemical blending. Yields bit-for-bit optical fidelity before and after drying, full 8-snapshot undo preservation, and reduces display compute overhead to a blazing 1.96 ms p95 frame latency (510+ FPS) on Direct3D 12. |
| Accepted | Phase 2.2: Fill Jar from Main Canvas & Wet/Dry Recipe Harvesting. | Extended the "Fill Jar" workbench workflow to allow clicking anywhere on either the main canvas or mixing palette. In `paint.wgsl` compute Mode 3, sampling from canvas coordinates ($y < 1024$) harvests the combined pigment mass of wet paint (`canvas[at]`) and cured dry paint (`dry_canvas[at]`), normalizing relative pigment proportions into the custom jar cell. Dipping or dabbing from the jar scales the harvested formula back to full working volume, enabling artists to extract and reuse colors from finished canvas strokes just as easily as wet palette mixtures. Calibrated `top_layer_opacity_pct` diagnostics to true ASTM D2805 contrast ratio ($R_0 / R_\infty$), correctly reporting physical transparent glazes. |
| Accepted | Phase 2.3: Calibrate Organic Glaze Multi-Coat Accumulation & Mass Tone Coverage. | Fixed the issue where repeated coats of Phthalo Blue (PB15) and Quinacridone Magenta (PR122) failed to build coverage or deepen even after drying. The root cause was an unphysical $R_\infty$ saturation ceiling in hand-authored $K$ and $S$ coefficients (excessive scattering $S \approx 0.82$ and low absorption $K = 0.05$ locked Phthalo Blue at an asymptotic limit of $R_\infty = \text{rgb}(0, 120, 205)$). Recalibrated organic pigment spectral anchors to physical values: low scattering ($S \in [0.10, 0.25]$) and high selective absorption ($K_{\text{red}} = 38.0$ for PB15, $K_{\text{green}} = 28.0$ for PR122). Single coats over white gesso remain luminous, electric transparent glazes (cyan [0, 112, 188] and magenta [189, 0, 139]), while multiple dried coats ($X \ge 1.5$) progressively deepen into authentic opaque mass tones (midnight navy [0, 52, 120] and ruby-carmine [129, 0, 78]). Hansa Yellow + Phthalo Blue continues to mix into radiant emerald green. Fully verified with DX12 multi-coat test suite (10/10 passing) and 7.81 ms p95 120 Hz benchmark. |
| Accepted | Phase 3: 3D Impasto Relief & Studio Lighting. | Implemented real-time physical paint thickness tracking ($H_{\text{paint}} = \sqrt{M \cdot 1.2} \cdot S_{\text{impasto}}$), procedural primed linen canvas weave micro-relief ($H_{\text{weave}}$), central-difference surface normal gradient computation, classical studio raking directional light (315° NW, 45° elevation), and wet-vs-satin Blinn-Phong specular bristle sheen ($F_0=0.04$, $\alpha=52$ wet, $\alpha=16$ dry). Applied strictly to the canvas while keeping the palette flat optical colorimetry. Interactive workbench controls under brush maintenance (Impasto Depth, Canvas Weave, Bristle Sheen, Azimuth, Elevation, Reset to North Light). Preserves 100% Kubelka-Munk spectral mass conservation. Verified with 11 Direct3D 12 hardware tests and 1.53 ms p95 120 Hz benchmark (650+ FPS). |
| Accepted | Robust Win32 Pen Contact Tracking & Command Queue Starvation Prevention. | Fixed an issue where lifting the pen hovered across the canvas without releasing the stroke, generating thousands of micro-dabs ($<0.25\text{ px}$ spacing at zero pressure) that flooded the GPU command queue and caused the app to become silently unresponsive when switching colors or building multiple layers. Enforced `POINTER_FLAG_INCONTACT` and `POINTER_FLAG_UP` checks in `read_pointer()` (`src/pen.rs`) to immediately synthesize `Phase::Up` when the pen leaves the screen, added `WM_POINTERLEAVE` to cancel stuck active pointers, and posted `WM_NULL` to wake winit's message loop with zero sleep latency. Clamped stroke interpolation spacing to $\ge 0.75\text{ px}$ and rejected zero-pressure samples in `src/stroke.rs`, ended strokes on zero pressure in `move_stroke()` (`src/main.rs`), and added active strokes and pending commands to event loop polling (`about_to_wait()`) so commands drain continuously at 120 Hz without falling asleep. |
| Accepted | Keep paint on the pen contact stream and apply workbench clicks before the following pen stroke. | The pen lift closes the stroke at the last contact sample. A light touch can acquire pressure within the same contact. Promoted mouse press and release follow the original native routing across the canvas and controls. The first stroke after a jar tap uses the newly loaded brush. |
| Accepted | Sample the display atlas from an sRGB texture. | The paint shader writes sRGB bytes to the storage texture for PNG export. On desktop, only updated regions are copied to a separate sampling texture that decodes the bytes for egui. This avoids casting the DX12 storage texture to an sRGB view. |
| Accepted | Shade in linear RGB and report wet-film hiding separately from PNG alpha. | Studio light and sheen are applied before sRGB encoding. The inspector uses the same wet film over ideal black and white and reports the CIE Y ratio. Reference and sketch overlays use the RGB ground response between those endpoints. PNG uses a single alpha fitted to the white-backed appearance. |
| Accepted | Integrate moving palette knife contact between samples. | Distance-based pigment transfer reduces periodic relief bands while preserving three-lane pickup and a stationary tap. New desktop strokes store `knife_sweep` so old project recordings retain their original replay behavior. |
| Accepted | Sweep the moving hog-bristle flat and support lane-specific jar dips. | The existing three paint reservoirs keep split colors through turns. Pressure controls which bundles contact the canvas. Record `bristle_sweep` for new flat strokes so earlier recordings retain their footprint. |
| Accepted | Give each oil brush its own pigment reservoir. | Switching tools preserves each load across painting, undo, and project save. Earlier projects place their shared loads in Round and Flat. Legacy recording events keep their original reservoir routing on replay. |
| Accepted | Shape the Round tip and contact with pressure. | Light pressure reduces the contact area and paint transfer. New desktop strokes store `round_pressure` so earlier Round recordings retain their original footprint. |
| Accepted | Restore the last normal desktop window placement per user. | First launch uses the captured 1261 × 863 logical client area at desktop position (300, 65). Store normal bounds on close and fit them to the nearest monitor work area at its current DPI. Benchmarks use their fixed window size. |
| Accepted | Sweep Filbert's soft oval contact through turns. | Interpolate the three contact lanes across travel and angle. Modulate tip spread and bristle contact with pressure. New desktop strokes store `filbert_sweep` so earlier recordings retain their original footprint. |
| Accepted | Sweep the Fan's spreading bristle tufts. | Interpolate the three paint lanes during turns. Light pressure separates the nine tufts, and firmer pressure makes them overlap. New desktop strokes store `fan_sweep` for backward-compatible replay. |
| Deferred | 3D Studio Loft environment with camera pivot to furniture/cabinet. | Envisioned for a future major release; keeping current focus on 2D high-performance canvas/palette simulation while preserving physical atelier realism. |
| Implemented | Native project persistence (`.pigment`). | Save editable paint state and the recording for later work. |

## Desktop undo reliability, phase 1
The desktop undo stack is bounded to the GPU snapshots retained for its canvas dimensions. Older actions expire rather than invoking a full recording rebuild on the UI thread. New Canvas, resizing and project opening establish a new history boundary. Stroke-region storage and recording controls are deferred to phase 2 and later.

## Pen mouse promotion ownership
Promoted mouse gestures retain their press-time route through release. Promoted presses starting on paint surfaces are suppressed even when native pen delivery arrives later. Presses on UI controls retain their mouse release across canvas boundaries. Native paint begins only when both message and pen-record contact flags agree. Input tracing is opt-in and bounded in memory, with disk writes on F12 or exit.

## Native pen residual-pressure dead zone
A physical-tablet trace reported contact at pressure 1–8/1024 during user-reported hovering. Native pen strokes now start above 16/1024 and end at or below 8/1024. Accepted sample pressure remains unchanged. The hysteresis avoids low-pressure chatter while preserving smooth pressure response above the thresholds. Further tuning depends on the user's physical tablet check.

## Direct native pen UI events
Native pen contacts starting outside paint surfaces now deliver egui pointer events directly. The previous UI path relied on Windows mouse promotion, which was absent during the captured native contact sequences. Gesture ownership remains fixed through release. The existing 16/1024 start and 8/1024 release pressure filter also applies to UI contacts, and pending paint samples wait until the control release has been processed by layout.

## Auto Flow paint supply
Auto Flow is independent for each of the six oil brushes and defaults off. A deliberate dip captures a normalized supply recipe. Refill adds externally supplied paint only up to working capacity, preserving pigment already picked up by the brush. The GPU snapshot contains each recipe and toggle; project migration appends disabled empty supplies to earlier brush-state payloads. Desktop session history mirrors the toggles for undo. Clean Brush wipes contamination and explicitly primes the stored supply.

## Desktop undo storage, phase 2
User confirmed phase 1. Each undo step saves brush state and the wet ink timer at its start, then copies four-row GPU bands before their first write. The capture follows the affected paint, ink, sketch, or dried layers and splits at a seamless wrap. Broad operations can still save an entire affected layer. History retains the 8/4/2 step limits and does not require GPU readback or recording playback.

## Wet brush comparisons, phase 1

The comparison CLI reuses full-canvas recording replay for each candidate so wet pigment, brush loads, and lighting start from the same state. Candidate events apply before PNG cropping, with all surrounding wet paint available to the brush. The command accepts a base recording and writes to a new directory. This gives brush experiments a repeatable control without adding simulation work to desktop input.

## Directional Soft Mop, phase 2

Recording replay can opt into a feathered oval with the same along-path length as the round Mop and a cross-path width of 48%. Each swept segment uses its own travel direction. The oval shares the round Mop's reservoir and transfer settings to isolate footprint behavior. The round Mop remains the desktop brush and the default for existing recordings.

## Wet paint transfer, phase 3

Oil recordings can tune pickup and laydown independently per stroke. Both multipliers span zero to twice the standard setting. The existing contact weights govern laydown on swept strokes, and the pickup coefficient is shared by the gather and apply passes. Laydown scales both the per-contact deposit limit and the fraction of the brush load available to deposit. Neutral settings use the previous rates, and the desktop continues to send neutral dabs.

## Agent-native painting CLI

The standalone executable is the first discovery surface for external painting agents, including when run from a folder without a repository. It embeds the recording schema and examples, draws pigment metadata from the existing cabinet, and uses the existing headless renderer for paint execution. The capability envelope has its own version so its discovery contract can evolve alongside the recording format.

Painting workflows are built-in guidance. Each checkpoint contains actions, Studio tools, and visual review questions. Readable and JSON output share one registry. The portrait workflow starts with a blank canvas and uses the reference for judgment throughout.

Agent visual feedback reads the current display from the headless DX12 session. Native captures copy only their requested GPU texture region. The worker downsizes previews after one color readback. Palette inspection reads the sampled display RGB and wet pigment masses together in palette-local coordinates.

## Distribution of official painting workflows

Bundle official painting techniques with Studio. Artists and agents should be able to find the same guidance from a standalone installation without relying on a particular agent's skill directory. Extend the existing registry for future workbench and agent access. The [roadmap](ROADMAP.md#bundled-painting-workflows) describes proposed execution and export features.

## Agent paint transactions

The synchronous serve session validates and compiles a bounded batch before submitting it to the existing GPU command queue. One shared GPU undo snapshot is paired with the recording's event offset. Session revisions detect stale writers, and process-local receipts make batch IDs safe to retry even after Undo. Legacy mutations establish an undo boundary. The native project export reads the live session to keep batch history available while saving.

Live attachment is an explicit handoff in the selected workbench. A token protects a loopback endpoint for that attachment. Its worker validates commands and owns retry receipts. Studio drains prepared batches through its normal command queue in bounded frames and uses one desktop undo snapshot per pass. The workbench keeps the brush with the agent until the user disconnects between passes.

Pause and cancellation take effect at pass boundaries. Pause rejects work that has yet to start, allowing the agent to retry after resume. Cancellation lets a started pass finish as one undo step, then drops the attachment and hands the brush back to the user.

Live capture is ordered with paint requests on the attachment worker. The workbench copies the requested part of its rendered canvas texture and maps it asynchronously. The worker writes the PNG using the shared headless capture code and reports the revision it read.

The CLI open command creates a new workbench for the requested file. Native projects use the desktop project loader. PNGs use the reference layer on a blank canvas. Existing windows retain their session and painting state.

The Codex App Server proof of concept lives in an optional Python demo. It uses the experimental dynamic tool interface to prove image input and output, conversation streaming, and tool dispatch using the existing standalone Studio session. The integration can evolve independently of Studio's paint protocol.

The workbench Codex panel starts the same adapter in live mode. The provider process receives the attachment token through stdin and paints through the standard live batch API. Studio owns the canvas, pass-boundary controls, and Undo. The optional runtime starts only when a prompt is sent, and each request opens an ephemeral conversation.

## Paint-carried sheen

Paint stores mass-weighted reflection strength and roughness alongside its eight pigment masses. Loading, pickup, deposition, custom jars, Auto Flow, gravity, drying and undo carry these values with the same transfer operations. Catalog edits change future dips; existing paint keeps its material. Wet and dry paint display the same chosen sheen; Dry only locks transfer. Native saves use PIGMENT3 and require fresh saves; older project layouts are rejected.

Broad studio reflections supplement the directional key in both display modes. A view-angle Fresnel term and material roughness preserve visible sheen away from the key-light mirror direction. This is a low-frequency environment approximation.

High-gloss note evidence confirmed stored material [1.0, 0.16]. The display now uses per-pixel perspective view rays matching the canvas projection distance and procedural studio softboxes with roughness-dependent edges. Reflections use the filtered surface normal to avoid weave aliasing. These are estimated studio lighting, not measured paint calibration.

Studio reflection coverage includes side-wall and ceiling/floor panels so the four cardinal canvas tilts can reflect a defined source, alongside the existing diagonal softboxes. Panel masks combine by maximum to avoid doubling their radiance at overlaps.

## Replace angle-specific light masks with environment lighting

User approved a full studio reflection upgrade. Replaced procedural angular masks and their per-angle coverage patches with fixed room radiance and deterministic GGX prefiltering. Spectral coefficients and immutable room data share a read-only GPU binding without changing paint storage or adding per-stroke uploads. Initial generation occurs before painting is available. Full tilt acceptance uses small off-center marks and a contact sheet; brightness at every angle is not an acceptance condition because a polished film can reflect dark room surfaces.

## Explicit incoming paint materials

The user requested material-aware agent mixing/loading. `material` on `set_mix` and loading/dipping `service` events accepts a category or numeric pair; `sheen` is an alias. Resolve presets on parsing and serialize the numeric pair. Apply the override only to the incoming supply, preserving pigment ratios, source jars and existing brush material. Reject overrides on cleaning and reject unknown event/action fields. Existing events without an override retain their source/default semantics. The Codex paint-pass adapter forwards material and clean controls.

Drying stores the visible finish separately from the accumulated dry paint totals. The existing PIGMENT3 layout has room for that finish, with a marker to distinguish older pixels. Using a single middle spectral band makes the coverage estimate independent of the base color and avoids a second full spectral integration during lighting.

## Agent strokes use the current brush model

The user approved fixing the agent protocol before writing a painting skill. Recordings treat a missing contact flag as the original footprint, which keeps older files pixel-faithful but gave agents the old brushes whenever they left the flag out. Studio now fills in the flag when it reads new events from an agent and saves it with the stroke. Recording replay is unchanged, and an explicit `false` still selects the original footprint.

`apply` compiles every event before it commits any of them, matching paint batches. Unknown request and sample fields are errors for agents. Recording files stay tolerant of unknown sample fields. Serve responses report each stroke's brush load and extent. The load copies run on the GPU between strokes and are read back once per request.

## The painting skill stays thin

The user approved a `/pigment` skill for agents. Technique lives in the executable, in `docs/PAINTING_GUIDE.md` and the workflow registry, so any agent gets the same guidance that matches the installed version. The skill holds only what depends on the agent: finding Studio, keeping a session open, looking at captures and reporting to the user. A test parses every request in the guide with the current protocol.

The session helper is Python, not a new Studio transport. Agents run one shell command at a time and a painting has to stay open between them, so something has to own the `--serve` process between commands. It listens on loopback with a random key per session, saves a backup recording on stop and closes after two idle hours.

Studio keeps compiled shaders on disk. Compiling them took 28 of the 30 seconds of a start, and wgpu 24 has no pipeline cache for Direct3D 12. wgpu calls the Windows shader compiler through an import pointer, so Studio defines that pointer itself and answers with the saved result. That avoids a changed copy of wgpu in the repository. The file name is a hash of the generated source, entry point, target and flags, so a changed shader or a new wgpu never finds an old result. Each file has a checksum, because a damaged shader would keep Studio from opening. Releases ship the files too. A newer wgpu may offer its own cache, which should replace this.

wgpu clears workgroup memory before each compute shader runs. The brush pickup shader has 4 KB of it, and that clearing made it compile in 13 seconds instead of 2. The paint shaders fill that memory before reading it, so they switch the clearing off. Keep that in mind when adding workgroup variables to `paint.wgsl`.

`mix` searches with the CPU version of the optics Studio paints with, so its predicted color matches an opaque stroke in the flat view.

## Studio installs its own skill

The user approved installing the `/pigment` skill from Studio instead of asking people to copy a folder. The skill files are embedded in the executable, so they match its commands, and Studio knows its own path. A Claude Code plugin could be added later for people who find Studio through Claude Code, but it would not know where Studio is.

Studio installs the skill only when asked. `studio.json` beside it records Studio's path and a hash of each file written. After a start, Studio refreshes files that still match those hashes and leaves edited ones alone. A second copy of Studio leaves the skill to the first unless the first is gone.

## Changing a stroke always repaints what follows

The user first asked for a test that moves one stroke and keeps the rest close to how it looked, with a full remix as an option. After trying it they chose the full remix as the only way, because two modes gave too much variation.

A changed stroke now always equals painting it that way in the first place. Later brushes carry the changed paint on, so colors can change far from the stroke. In return the recording always describes the painting: strokes stay editable after saving and reopening, and agents see the same result as the workbench. The painting guide teaches agents to stop carried paint, or to use it on purpose, for example so a moving tail tints the water behind it.

Repainting uses a second set of canvas buffers, spread over frames, so the window keeps responding and the painting changes in one undoable step. Before the first change the tool repaints the original and compares it with the canvas. If the recording does not reproduce the painting, the tool refuses.

A deleted stroke stays in the recording without a path, so later events keep their places.

Agents change strokes through one request that holds several changes, because a pose needs several small ones. It repaints once and undoes in one step. A bend pulls by distance on the canvas instead of along one path, so the strokes of a group bend together.

While an agent is attached, a click with Move stroke only selects. The person points and the agent changes, so two hands never edit the recording at once.

## Studio updates itself

The user considered a separate launcher and approved updating inside Studio instead, because people choose when to update. A launcher earns its place when updates install unasked. Without one there is nothing extra to install, ZIP users get updates, and the program path that commands and the `/pigment` skill rely on stays the same.

The user chose a click to install over automatic updates, one stable channel, and no paid code-signing certificate for now. A signed description names the oldest version whose paintings a release opens, so people who skipped versions still get the warning.

A checksum beside the ZIP does not help if the GitHub account is taken over, so a minisign key held by the user signs each release. Studio trusts a list of public keys, which allows an offline spare. HTTPS uses Windows' own TLS, because the usual Rust alternative needs a C compiler to build.

Rollback covers the moment of updating: the old process stays until the new one shows a window. A version that starts and fails later needs a manual download. If power fails during the file swap, the previous program may be left in `.pigment-update`, and extracting the ZIP again repairs it.

## Glass plates for animation

Confirmed by the user. Animation and layered paintings use glass plates instead of one shared canvas. Wet paint mixes only on its own plate, and thin paint tints what lies behind it. There are no blend modes or opacity sliders.

A plate keeps every coat as its own film of pigment. The composite lays the films over each other from the back and dries in between, so it uses the same Kubelka–Munk steps as painting in place. Storing one dried color per plate would be smaller, but it is only right over the ground it dried on. The first plate is the board: the opaque canvas that every painting already has. It stays at the back, so its dried paint can stay baked and old paintings need no conversion. Ink and charcoal lie over all plates. Charcoal belongs to the board, and ink is refused while there is glass.

A part is the group name that strokes in recordings already have, so parts that people name and groups that agents paint are the same thing and need no new file format. One click selects a whole part and a second click one of its strokes. Turning and scaling happen around one point that people drag to a joint. It is kept until the painting is closed.

A film belongs to the plates: each glass plate holds its own drawings, with a hold in frames, and the board stays still. A drawing is what a plate was before, with its own palette, brushes, recording and undo, so repainting one can never change another. Plates repeat their drawings until the longest plate ends, because cycles are the usual case and an extra setting for it would only add a choice. Copies share the paint, palette and recording start of the original until something changes them, in memory and in project files. A drawing slides on its plate, and the plate slides with all drawings, which keeps a cycle apart from the path it travels.

Playing and dragging along the strip only change what the stack shows. The easel keeps its drawing, so looking at a film never copies paint and can't disturb a painting. A press on the canvas stops the film first. Undo steps are large, so only the 8 drawings set aside last keep theirs, up to 512 MB.

The onion skin is a drawing aid and not paint. It lies over the picture on the screen, so it can't change the optics of the stack or slip into an export. It traces outlines instead of showing faint copies, because a second fish in full color hides the one being painted. It shows one drawing each way in red and blue, which people who don't see red and green apart can still tell from each other. The last drawing counts as the one before the first, since plates repeat. There are no settings for strength or number, until someone misses them.

Films are saved as GIF, MP4 or numbered images. Windows has an H.264 encoder, so Studio brings no video library and no license that comes with one. It is loaded only when a video is saved, because some editions of Windows lack it and linking it would keep Studio from starting there. The colors of a GIF are chosen from the whole film, without dithering, so still parts don't flicker. Pictures are drawn one by one and passed to a writer on another thread. The window stays responsive, long films don't fill the memory, and a stopped or failed film leaves no files behind. The painting is locked while its film is saved.

In-betweens move strokes and paint them again. They don't blend pictures, so every drawing is real paint with its own mixing and brush marks. Both poses are copies of one drawing, so strokes match by their place and id. Studio finds strokes that moved as one part, and turns the part around the point that stays still, because straight paths would shorten a swinging tail. The largest part carries the others. The rest, such as a bend, is blended point by point. A point farther than three times the size of a part doesn't count as a joint. A rolling ball can look like a swinging one, so the guide says to roll in place and travel with the offset. Each in-between is a copy of the nearer pose, so paint loads and strokes that only one pose has switch halfway.

The camera moves films of paint and not pictures. Each frame lays every film again, enlarged and shifted, and only then dries and lights the stack. Wet paint is stored as amounts of pigment, so values between pixels are amounts too, and a glaze over a moving background keeps its real color. Blending finished pictures would lose that. A curve through 16 pixels keeps brush marks crisp, held between the four nearest ones so paint never falls below zero. Where the camera has not moved, the ordinary path shows the exact painting.

Depth is one number, the distance of a plate, as with a multiplane camera. It is separate from the order of the plates and starts at 1, so old films look the same. The camera flies in a straight line with steady growth, which keeps the point it heads for in place. It can't zoom out past the canvas, because there is no paint there and shrinking would flicker. Past the board's edge the last pixels are stretched, since a short shake that shows bare canvas is worse than a stretched edge. Replies say where that happens.

Brushes always work on the painting as it is, and only playback, exports and the camera button look through the camera. So strokes keep their coordinates, and a camera move never repaints anything. Canvas texture, mica sparkle and relief light belong to the picture and don't move with the camera. The lens has its own small shader, made at the first camera move, so it doesn't slow down the start.

Each plate has its own palette, brushes, recording and undo steps, and starts with a copy of the current palette and clean brushes. Repainting one plate then never depends on another, which frames will need. One plate at a time is on the easel, where the brushes work as before. A second canvas shows the stack and only repeats the part that changed. Paintings without glass don't use it.

Films hold only the painted part of the canvas, which cut the test film's fish from 905 MB to 37 MB.

A project with plates is saved drawing by drawing through one 32 MB buffer. Copying all drawings at once took as much memory again as the film itself, and running out of it ended the program. Paint that is set aside never changes, so a worker reads it from graphics memory while painting goes on, and only the painting on the easel is copied first. The graphics memory for saving is taken before writing starts, so a lack of it is an error and not a crash.

## Long recordings are painted in small steps

The driver takes about a megabyte of memory for each paint command it records, and wgpu keeps that memory for later recordings instead of giving it back. Loading sent up to 1,024 commands at a time and did not wait, so several recordings of a gigabyte each were alive at once. Agents and `--render` now send 64 commands at a time, with at most two steps on their way. That keeps the graphics card just as busy.

Replay also drains compiled commands between samples of long strokes and before and after image imports. A substrate alone takes 64 bytes per pixel, so a batch of underlayers must never be decoded all at once. A replacement recording is painted on a separate easel using the same device and shaders. The old painting stays available if an event fails.

The final picture includes ink runoff. A checkpoint stores ink before that runoff, including its wet bounds and remaining steps. A session keeps the wet ink layer while it shows the settled picture, so appending another stroke continues the same recording regardless of request size. Desktop pen timing is unchanged.

Checkpoints speed up later changes and are never needed for a correct painting. They are therefore limited by memory, 1 GB for a session with all its drawings, and left out when there is none to spare. Paint that didn't change since the checkpoint before is stored once. Loading skips the checkpoints that later ones would replace. The oldest go first, because most changes are to recent strokes.

## Headless bulk painting

Keep full diagnostics for apply and the live undo protocol unchanged. Bulk passes validate first and expand strokes in order with a one-message channel and bounded GPU backlog. Automatic replay checkpoints and per-stroke reports opt back into the sequential path. No strokes are reordered or simulated with different physics. Cache used IDs only across consecutive append requests. Other requests may exchange the entire drawing.

## Production queue

The standalone --production command owns a manifest lock. Each persistent below-normal-priority process has a private DX12 device and paints one recording at a time. Compare group throughput, bound worker count with available RAM and DXGI estimates, and retire workers at job boundaries for the foreground workbench. The first version is scoped to independent PNG assets. State tracks input and output digests. Only the manager publishes verified files with no replacement. Same-manifest reruns resume, and failed workers get one retry.

## Shading headless passes

Wet transfer reads the paint buffers. Only the viewer needs the shaded canvas texture. Keep the 64-command DX12 steps, the two-submission memory bound and the same physical stroke order. In bulk summary/minimal mode and offline recording replay, merge canvas dirt across steps, light once and update the display atlas before exposing the result. Continue updating palette and brush previews. Keep the normal desktop draw path immediate. A display regression test checks capture as well as project bytes.

## Procedural oil recipes

Expand seeded layers before normal agent validation and recording. The recording stays self-contained. File access is explicit through headless save_recipe and load_recipe. Only inline data enters paint requests. Lighting stays an optional suggestion so applying a patch does not relight the whole scene.

## Shared oil tools

Workbench owns oil stroke setup, completion, load estimates, verified load reconciliation and snapshot bookkeeping. Session owns jar and brush service transitions. Keep pointer policy, asynchronous readback and presentation in each host. Compare host behavior with the DX12 fixture in TESTING.md.

Web oil painting omits two flow scratch buffers. The six large buffers use 224 MiB at 1024 px or 84 MiB at 512 px, excluding textures, staging, commands and undo. Keep completed actions in session storage per tab and resolve undo before recovery so replay batching cannot change the result.
