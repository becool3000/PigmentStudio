# Mixing oil colors

For palette see [color harmony](COLOR_HARMONY.md). Choose a key such as cool silver, warm gold, blue violet, earthy neutrals or pale high-key light.

Read each formula as parts by mass. In channel order use Y Hansa yellow, B phthalo blue, M quinacridone magenta, W titanium white, U ultramarine blue, S burnt sienna, R cadmium red, K bone black. Divide by the sum for a `set_mix` recipe. For example Y5 B1 gives `[0.833333,0.166667,0,0,0,0,0,0]`. Start with less blue for yellow greens.

Studio 0.7.0 swatches in reading order, four across. Each hex value samples the center of a single 78 px round stroke on white at full pressure and 0.95 laydown. Ground, thickness, carry and lighting change the result. In a checkout see `docs/mixing-swatches.png`.

| Color | Parts | Center |
|---|---|---|
| Green | Y5 B1 | #006a20 |
| Red-orange | Y3 R2 | #f71f00 |
| Violet | M2 U3 | #440069 |
| Warm neutral | U1 S1 | #4b4542 |
| Olive | Y5 U2 S1 | #67652a |
| Peach | S1 W6 | #f4ddc4 |
| Sky | U1 W5 | #c7d5f5 |
| Mint | Y3 B1 W4 | #75c69e |
| Salmon pink | R1 W5 | #ffae92 |
| Amber | Y5 S1 | #f09300 |
| Turquoise | B2 Y1 W3 | #3bb1b1 |
| Deep violet | M2 B1 | #0f0031 |
| Orange plus blue | Y3 R2 B1 | #433112 |
| Green plus red | Y5 B1 R2 | #483713 |
| Violet plus yellow and white | M2 U3 Y2 W5 | #b386a7 |
| Deep teal | B3 S2 U2 | #003341 |

Yellow and red give orange. Start yellower than the red-orange above for citrus light. For red plus blue, choose the cooler magenta for clear violet. Warm red can dull the mixture. Complementary pairs lower chroma at different rates. Add the opposite hue gradually and compare a white tint alongside the full mass.

## Starting palettes

Follow the [physical mixing example](AGENT_TOOLS.md). Use mix_predict for a starting ratio, then deposit and mix two pigments on the plate. Sample the mixture and check brush_state after palette_load. Record any mismatch between predicted color and the wet result as an observation about that ground and load.

For a major work, first make a small study in a separate Studio session or folder. Keep the user's canvas untouched. Arrange pure pigments in one row, secondary mixtures in another and complementary neutrals beneath. Compare white tints if available and mass tones. Without black, try several ultramarine and sienna ratios and judge the deepest useful dark. A restricted palette applies to every test as well as the final painting.

Cross equal wet stripes at pickup 0.2, 0.9 and 1.8. Reset the brush between trials and keep width, pressure and laydown constant. Inspect the crossing and the trail. Choose a shadow, a light, a transition and a pickup range from the result. Save the study separately. For a fresh scripted painting, inspect nonzero channels across every set_mix in the recording and account for any other pigment sources before claiming a palette count.

- Landscape uses Y U S R W. Vary yellow and ultramarine through the foliage, then cool distant hills with sky.
- Zorn-inspired uses Y S R K W. Approximate ochre with yellow and sienna. Try black and white against warm skin for relative coolness.
- Impressionist uses Y R M U B W. Mix greens from the blues and yellow. Alternate warm sun and violet shade in small marks.

Try three adjacent tests on a separate study canvas. Paint both parents, a premix and a wet crossing. Compare at arm's length. Keep one streak of each parent beside the mixed passage in the painting.
