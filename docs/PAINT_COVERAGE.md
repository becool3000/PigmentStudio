# Paint coverage

Decide where ground should show through. Exclude transparent backgrounds, deliberate dry-brush breaks and washes from coverage checks.

Inspect a transparent export at full resolution over dark and light grounds. Look inside sharp corners and along boundaries. The film team flagged alpha under 225 inside figures and the texture team tried 200 on opaque terrain. Adjust to the medium.

Press a small Round into corners first, then lay the full coat with spacing near half the brush width. Use a local dark ground under dark planes. Allow a small overlap at joins, about six working pixels in the reported trial. Leave out thick hidden areas that would show as ridges under raking light.

Patch holes in the surrounding color and inspect again. The film team measured a drop from 1.19% to 0.50% uncovered on their worst plane after corner preparation. Treat this as a case study.

## Studio checks

Run inspect_coverage with an include mask for the silhouette. Save a mask for plan_corrections with spacing 1. Inspect the transparent result again after the first few gestures. See [Agent tools](AGENT_TOOLS.md) for requests and limits.

## Target planning

Use plan_clip for an exact hard oil silhouette. Supply a polygon, white mask or both. Copy clip to paint_region or gesture. Target and repair plans already carry their own contacts. Turn tiling off. Check the actual alpha after painting. See [Agent tools](AGENT_TOOLS.md) for the protocol.
