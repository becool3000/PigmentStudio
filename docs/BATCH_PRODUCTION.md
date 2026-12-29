# Batch production

Run the [assets lesson](QUICKSTART.md) to produce ten material studies and a comparison sheet. Reopen a blank project between assets to isolate the brush history.

Before a film pass in `--serve`, check [Production safeguards](PRODUCTION_ANIMATION.md#production-safeguards-in-074).

```json
{"op":"session_info"}
{"op":"estimate_film","additional_drawings":24}
{"op":"preflight_film","out":"review.mp4","max_edge":720}
```

Read current limits and drawing memory. Forecast additional editable poses, excluding holds. At 70% recheck capacity, at 85% consider streaming, and at 95% save the project. For streaming preflight include the same count and loop settings as stream_film. Check data.ready, errors and warnings before issuing the real export. Estimates depend on painted area, palette sharing and dried layers.

See [Procedural painting](PROCEDURAL_PAINTING.md) for seven seeded oil tools, save_recipe, load_recipe and reusable layered paint_recipe events. Use `guide PROCEDURAL_PAINTING.md` from Studio.

For 0.7.4 headless sessions see [Recovery and cancellable jobs](AGENT_TOOLS.md#recovery-and-cancellable-jobs). Enable opt-in native snapshots before long passes. Check session_info for errors and save explicitly before starting a job.

```json
{"op":"set_autosave","enabled":true,"directory":"recovery","interval_seconds":120,"keep":3}
{"op":"autosave_now"}
{"op":"list_recovery","directory":"recovery"}
```

Use run_job with a new directory and nested request to monitor apply, bulk_apply, load_recording, render_film or stream_film. Read progress.json externally and create cancel in that directory to stop. A cancelled paint pass keeps completed events. Check details.code before retrying.

Dry-run the script against a stand-in first. Count events and validate filenames. Keep one owner per output and a reproducible seed. Store scripts, input versions and approved captures.

Use apply_batch for undoable edits within its 64-event limit. For reproducible long passes try apply in chunks up to 4,000 events, measuring on your hardware. This is a trial size. Save a checkpoint before a large pass. Cache mix results. Group loads by color only where wet stroke order permits.

Keep --serve open and drain stderr separately. Avoid shell deadlines around the whole session. Progress appears on stderr during sustained processing. ping reports gpu_memory in allocated and reserved bytes when available, or null. These are device allocator figures. Monitor system RAM as well. Increase concurrency only while throughput improves.

Use save_recording with a .json.gz path for compact storage and load_recording with that path to replay. Keep .pigment for plates. Verify the output before marking a job complete. Close stdin and wait for exit. Check the exit code and studio.log before diagnosing a crash.

## Long passes in 0.7.1

Start with a small `apply` to check pickup and coverage. For a reproducible pass use a persistent `--serve` session and send one line per request. Start with 512 to 1,024 events. Preserve order, including brush loads. Imports must use `apply` separately.

```json
{"op":"bulk_apply","diagnostics":"summary","profile":true,"events":[{"type":"set_mix","brush":"round","recipe":[0,0,0,1,0,0,0,0]},{"type":"stroke","brush":"round","surface":"canvas","diameter":16,"samples":[{"x":20,"y":28,"pressure":0.7},{"x":150,"y":68,"pressure":0.9}]}]}
```

- `summary` (default) gives applied event, stroke and sample counts. `minimal` gives only the event range and revision. Both skip brush-load copies and per-stroke reports. Region guards still apply. Check the result with capture or inspect_coverage.
- `full` also gives assigned IDs, bounds, brush loads and warnings as in apply. Use it for troubleshooting. It uses the regular submission path.
- Set `checkpoints:true` to keep intermediate edit checkpoints. Otherwise the starting checkpoint and earlier history remain available. A later edit may take longer to replay. This flag controls the internal replay cache. Save named workspace checkpoints explicitly.
- Bulk requests validate the pass before painting and break the undo chain like `apply`. They are not idempotent. After a lost response inspect the recording before retrying. For undoable, retryable work use `apply_batch`. Attached sessions use the live protocol. Keep portrait passes within 64 events.
- `profile:true` adds a completion wait. Compare validation, ID indexing, background preparation, GPU span and elapsed milliseconds on equal inputs. GPU span includes idle intervals between submissions and can be null if timestamps are unavailable. Stages overlap. Elapsed time excludes JSON decoding and later PNG export. For routine production leave profiling off.

## A resumable Windows queue

Use this for independent recordings. Paint the first asset, approve it, save its recording and verify a replay before scaling up. Keep the working files unchanged until the queue finishes. Every job starts from its own recorded state. A shared recording with a different underlayer per job also works. Keep dependent frames and editable plates in one session.

Save a UTF-8 JSON manifest called `queue.json`. Paths are relative to the manifest. Imports inside recordings resolve next to their recording.

```json
{
  "workers": 0,
  "jobs": [
    {"recording":"grass.json.gz","out":"assets/grass.png"},
    {"recording":"rock.json","out":"assets/rock.png","mode":"transparent"},
    {"recording":"bark.json","out":"assets/bark.png","mode":"normal","normal_convention":"gl","bit_depth":16}
  ]
}
```

```powershell
pigment-studio-ink.exe --production queue.json
pigment-studio-ink.exe --production-status queue.json
pigment-studio-ink.exe --production-pause queue.json
pigment-studio-ink.exe --production-resume queue.json
```

The first command owns the queue. Issue the others from a second terminal. The installed skill can use `python <skill>/scripts/studio.py cli` in place of the executable. Drain stderr for progress and read the final JSON from stdout. Allow enough time for a long job. Pausing or bringing the Studio workbench to the foreground stops new work at the next group boundary and releases idle workers. Running jobs finish. Resume clears the pause marker. After an exit, run the first command again.

- Omit `workers` or use `"auto"` or 0 for automatic selection. The manager starts one low-priority worker, samples local DXGI budget and usage, checks free system memory, and tries up to four workers while event throughput improves. These estimates vary with artwork and background activity. Use an explicit ceiling from 1 to 8 for measured workloads. Memory guards still apply. With missing telemetry it runs one. If RAM is too low the command stops and can be rerun later.
- The optional top-level `shared_recording` supplies missing job recordings. Each job accepts `underlayer`, one `mode` (color, transparent, height, normal, albedo, roughness or specular), `bit_depth` (8 or 16), `smooth_height` and `normal_convention` (dx or gl). Use `--render` with a comma-separated mode list for several maps from a single replay.
- Give each output a unique PNG filename. Use a new output directory for a new edition. Studio decodes the PNG, checks dimensions and bit depth, then publishes without replacing existing files. Review content yourself with inspect_scale, inspect_tile or inspect_composite.
- Keep `queue.json.state.json` beside the manifest. Receipts bind inputs, settings and Studio version to the PNG digest. A matching file is skipped. A missing output is rebuilt. Move aside a changed, corrupt or unrecognized output before retrying. The manager retries a crashed worker once. Inspect failed entries and rerun after resolving errors. A lock prevents two owners of the same queue. Leave the lock file in place. It is released by Windows on exit.
