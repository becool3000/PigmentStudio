# Target-guided painting

Use a flat study to plan the big shapes, local colors and light. Keep it registered to the canvas, including any crop offset. Preserve a small palette of named recipes across passes. Use a reference you have permission to reproduce when matching a specific image.

1. Mark where variation is welcome and where shape accuracy matters. A face may need close agreement while a sleeve can keep broken paint.
2. For opaque cutouts, try a matte white base extending two working pixels past the silhouette. Dry it and trim the finished export to the intended outline. For clouds, inset white to avoid a bright fringe.
3. At 1.5 times delivery size the film team used Flat 32, Filbert 23 and 13, then Round 7 and 4. They dried between coats with zero pickup. Preserve wet paint for an alla prima brief.
4. Compare an unlit capture with the study. Check alpha separately. In an external script, take the largest absolute RGB channel difference per pixel. The film team tried thresholds of 34 then 44 out of 255, or alpha below 225 inside the figure. The higher final threshold leaves small differences alone.
5. Correct only faulty patches. Stop when the silhouette and focal features read at delivery size. Recheck under the final light for buried ridges.

## Studio checks

Use inspect_difference with a matching target and mask output. Inspect the biggest regions, protect accepted features and plan_corrections separately for each local recipe. See [Agent tools](AGENT_TOOLS.md) for requests and limits.

## Target planning

Run material_presets, then plan_target on an aligned PNG. Begin with stage block and limit 8. Reuse palette, seed and next as start. Submit the reviewed events with apply. Reset start for model and detail. Each refinement reads the current canvas. Protect successful regions with a white-on-black protect PNG. To limit pigments, supply palette containing only the allowed mixtures, including the intermediate greens or neutrals you want. See [Agent tools](AGENT_TOOLS.md) for the protocol.
