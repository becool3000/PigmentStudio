# 0.7.4 display shader experiments

## Reproduce the comparison

Run on an idle Windows desktop with the app closed. Use the same adapter, driver and power settings for both builds. For a baseline, use the 0.7.4 test harness with the shader from commit 8489f82 in a separate worktree. Use a separate output directory for each run.

```powershell
$env:PIGMENT_PROBE_DIR = "target/probe-074"
New-Item -ItemType Directory -Force $env:PIGMENT_PROBE_DIR
cargo test --locked dx12_relight_benchmark -- --ignored --nocapture --test-threads=1
Remove-Item Env:PIGMENT_PROBE_DIR
```

The probe paints four dabs on 1024 x 1024 linen, then adds a 16 x 16 grid for dense coverage. Each scene rotates the light through 36 angles, rotating the order of conventional gloss (0), neural gloss (1) and neural Reflection Only (2). Four warmups per mode precede 32 measured samples. Each sample includes host encoding, submission and the wait for GPU completion. These are synchronized wall times in the test profile. Readback and hashing happen after timing. Compare the printed SHA-256 hashes of the final RGBA buffers and inspect the six PNGs.

## RX 5700 XT on DX12

Each cell gives median / p95 in milliseconds. Timings vary between runs. Use the slower repeat when estimating gains.

| Scene | Mode | Original | Optimized | Repeat |
| --- | --- | ---: | ---: | ---: |
| Sparse | Conventional | 2.933 / 3.039 | 2.033 / 2.537 | 2.602 / 2.752 |
| Sparse | Neural | 2.938 / 3.359 | 2.024 / 2.498 | 2.600 / 2.745 |
| Sparse | Reflection Only | 2.845 / 3.000 | 1.841 / 2.403 | 2.404 / 2.572 |
| Dense | Conventional | 3.729 / 3.849 | 3.267 / 3.954 | 3.730 / 4.076 |
| Dense | Neural | 3.723 / 4.056 | 3.355 / 4.795 | 3.735 / 3.895 |
| Dense | Reflection Only | 3.702 / 4.077 | 2.067 / 2.633 | 2.586 / 2.771 |

All six final RGBA hashes matched the original in both runs. Sparse neural median fell about 12% on repeat. Dense Reflection Only fell 30%. Dense full-color medians were effectively unchanged on repeat and some p95s rose. These results do not establish a speedup for stroke simulation or complete paintings.

## What survived testing

- Skip oil reflection calculations at zero coverage. Keep diffuse linen relief and the reflection debug output. Alone this reduced sparse conventional median from 2.938 to 2.521 ms in the initial two-mode probe. Dense conventional p95 spiked to 6.830 ms in that trial.
- Skip spectral body color only for a lit canvas in Reflection Only. Preserve palette color, unlit display, material maps, spectral mixing and brush transfer.
- Rejected sharing neighboring height calculations through paired vector lanes. Dense neural median moved from 3.691 to 3.710 ms and sparse neural from 2.499 to 2.571 ms. Extra export complexity had no measurable payoff.
- Rejected removing the zero dry feature from the hand-authored network. Dense neural median was 3.753 ms, comparable to the retained model's repeat. The CPU reference checks both outputs over 4,096 combinations of combined film mass and normal Z. Maximum absolute error was 1.1921e-7. This verifies implementation agreement only. Evaluating trained weights against physical reference images remains future work.

## Desktop check

The release build with `--benchmark` presented 1,196 paint frames from 1,200 input samples at 120 Hz. Total p95 was 2.16 ms. Stage p95s were 0.03 ms acquire, 1.11 ms encode, 1.02 ms GPU and submit, and 0.14 ms present. Frame coalescing differed substantially from the 0.7.3 run, so these desktop measurements cannot isolate a shader speedup. Physical pen and 100% and 150% display scaling checks remain open.
