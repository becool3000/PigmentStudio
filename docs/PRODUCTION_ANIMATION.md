# Production animation

Lock the scene dimensions, palette, light, thresholds and seed. Generate jitter, angle and size for the full scene grid before cropping. Subtract each crop origin from scene points and discard outside points last. Restarting a random sequence inside each crop changes which marks land on stationary features.

Paint eight consecutive drawings including a moving crop. Compare adjacent renders in scene coordinates over stationary regions only. Record mean absolute channel change and inspect the worst pair. In one reported courtyard shot this fell from 7.7 to 1.1–1.6 on an eight-bit scale. Measure scale changes separately. A fixed grid can still slide across moving forms.

Use full-resolution guides, named stroke groups and pose-specific contact shadows. Cache identical poses only when light, palette, scale and all paint inputs match. Try holding each drawing for three frames at 24 fps. Preview playback before committing a batch. Keep editable originals for revisions.

## Studio checks

Use inspect_difference between registered PNG frames with include limited to stationary areas. Inspect changed regions visually. Deliberate motion belongs outside the mask. See [Agent tools](AGENT_TOOLS.md) for requests and limits.

## Target planning

For plan_target keep the target canvas size, palette, seed, spacing and material fixed across a shot. A changed crop shifts the planning grid. Render eight frames and check static regions for flicker. See [Agent tools](AGENT_TOOLS.md) for the protocol.
