# Production quality checks

For animation, run inspect_flicker over eight registered PNGs with a static include mask. Check worst_pair in motion. Test transparent edges over contrasting backgrounds and review light_keys separately.

Write down the intended value order, focus and delivery conditions. Capture each named pass and keep the last accepted version.

1. Inspect a thumbnail for shape and focus. Check color with studio lighting off to avoid chasing reflections. Restore final lighting and inspect relief separately.
2. Inspect full-size crops of corners, contacts, faces and hands. Check thin paint on contrasting backgrounds. Preserve intentional texture.
3. Check the delivered result in context. View game art at camera scale, tiles repeated, and animation in motion. Inspect the worst frame pair separately.
4. Change one suspected cause per trial. Compare before and after in the same light. Reopen saved files before retiring the session.

Label evidence as measured with units and sample count, production-tested for a specific project, visual judgment for appearance, or experimental for unverified ideas. When several settings changed together record the uncertainty.

## Studio checks

Use inspect_difference and inspect_coverage on full resolution paint. Check any plan_corrections with plan_marks before applying. Finish with inspect_tile, inspect_scale or inspect_composite according to the delivery format. See [Agent tools](AGENT_TOOLS.md) for requests and limits.

## Target planning

Before accepting a plan_target page, check revision and inspect the proposed strokes with plan_marks. Apply a small test and check inspect_difference in albedo mode, then inspect_coverage. Preserve good passages with protect. A lower error alone cannot decide whether a painting improved. See [Agent tools](AGENT_TOOLS.md) for the protocol.
