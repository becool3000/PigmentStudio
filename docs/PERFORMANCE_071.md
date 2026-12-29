# 0.7.1 production measurements

Windows, Direct3D 12, AMD Radeon RX 5700 XT, release build. The workload is After the Rain VII, a wet 1600 × 900 canvas with 36,572 events including 16,266 strokes. The original painting and replay data are local artwork. The repository script can replay other current-brush recordings. See [Testing](../TESTING.md#production-performance).

## Painting

The script keeps Studio open, resets the recording between cases, sends the same ordered events, exports PNG and compares all bytes with the approved original. Times include Python submission and PNG export. Bulk requests enable profiling, summary counts and no new automatic checkpoints. Regular apply keeps full diagnostics and checkpoint behavior.

| Trial | Regular chunk | Bulk chunk | Regular seconds | Bulk seconds |
| --- | ---: | ---: | ---: | ---: |
| Initial pipeline | 64 | 1024 | 38.500 | 37.485 |
| Deferred canvas shading | 64 | 1024 | 57.859 | 35.438 |
| Deferred shading, equal request sizes | 1024 | 1024 | 82.297 | 30.734 |

All six PNGs matched the original byte for byte. At full size the egret feather edges, horizontal reflections, and fine reed tips were preserved. The automated bulk test also compares the displayed preview and underlying painting, including ink and wet paint. It checks that the initial checkpoint survives and that a rejected pass leaves the project unchanged.

The first trial saved only about one second. Inspection showed the offline renderer shaded the canvas every 64 GPU commands even when no one saw the intermediate result. The second implementation defers that shading until the pass ends and keeps up to two submissions in flight across step boundaries. This leaves immediate desktop drawing intact. The equal-size comparison took 63% less elapsed time for bulk mode. It measures the combined effect of reports, automatic checkpointing, scheduling and shading. Larger regular requests can create several compressed checkpoints per request. Variation between trials means these results cannot isolate the benefit of a single change or predict other hardware.

The final bulk pass measured 29.44 seconds on the GPU timeline, 0.111 seconds of background preparation, 0.079 seconds of validation and 0.009 seconds indexing IDs. GPU time includes submission gaps and overlaps CPU work. Use per-kernel measurements before choosing a shader approximation. A fast preview should be compared with the approved render at full and delivery sizes, including wet pickup, metallic highlights, glazes and thin strokes.

## Queue and interaction

- Five independent PNG jobs exercised 8-bit, 16-bit and transparent output. With a slow second worker in one run, auto selection stepped down from two workers to one. A repeat on the optimized build sustained two. A fixed worker count cannot be inferred from this sample.
- Checked the manifest lock, pause, resume, rebuilding one missing output, and refusing to overwrite an unrecognized output. Terminated a test worker during the VII job. The replacement worker finished the job with an exact PNG match.
- Release 120 Hz benchmark on the optimized build presented 1,189 frames for 1,200 inputs. Total p95 was 2.76 ms. Stage p95 values were 0.04 ms acquire, 1.36 ms encode, 1.53 ms GPU and submit, and 0.18 ms present. These are separate percentiles.
- Still to test on hardware are pen pressure, lift, 100% and 150% display scaling, and foreground handoff with an active artist. Running work is allowed to complete before workers yield.
