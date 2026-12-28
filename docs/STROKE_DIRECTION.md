# Stroke direction

Trace a few long paths over the study first. Follow the swell of a cheek, a fold or a wave. Stop before crossing into another material. In featureless passages use those paths as a fallback.

For scripted targets, smooth brightness over about two pixels, compute horizontal and vertical gradients x and y, then average x², xy and y² locally as A, B and C. The edge tangent in radians is 0.5 atan2(2B, A−C) + π/2. Ignore unreliable directions on flat patches. Reverse the tangent when necessary to keep the path continuous.

Production starting points for random turn, in radians of standard deviation per stroke, were 0.10 for figures, 0.15 for objects and water bases, 0.25–0.35 for snow, 0.35–0.60 for broken earth and 0.50–0.70 for grass. Keep a shared wind direction across clumps. Sample once per stroke to avoid trembling lines. In animation derive variation from the scene grid.

## Target planning

The plan_target tool follows local edge tangents in both directions. Supply direction_map for surfaces with weak edges. Red 0 means horizontal, 128 vertical and 255 horizontal again. Set turn_deg to zero to inspect the flow alone. Keep seed fixed when comparing variants. See [Agent tools](AGENT_TOOLS.md) for the protocol.
