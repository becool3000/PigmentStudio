# Batch production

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
