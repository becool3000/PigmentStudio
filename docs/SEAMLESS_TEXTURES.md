# Seamless textures

Use T in the desktop app or send this request before painting through --serve.

    {"op":"apply","events":[{"type":"set_tile","enabled":true}]}

A stroke can override the current setting with its tile boolean. Omit the override to inherit the setting. Turn wrapping off for separate objects on a sheet.

    {"op":"apply","events":[{"type":"set_tile","enabled":false}]}

Start with a repeating design. Test a diagonal mark across a corner and inspect all four corners. Wrapping brush contact cannot repair a mismatch in the underlying design.

Compare mean absolute channel steps across left/right and top/bottom joins with adjacent columns and rows inside the tile. Check alpha too. A larger step deserves inspection, especially after resizing. Identical border pixels are unnecessary. Check for repeating landmarks from the game camera.

## Studio checks

Run inspect_tile with out for a 2 by 2 sheet. Check left_right and top_bottom before and after inspect_scale. Compare the seam with max_interior. See [Agent tools](AGENT_TOOLS.md) for requests and limits.
