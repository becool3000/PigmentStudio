# Batch production

Dry-run the script against a stand-in first. Count events and validate filenames. Keep one owner per output and a reproducible seed. Store scripts, input versions and approved captures.

Use apply_batch for undoable edits within its 64-event limit. For reproducible long passes try apply in chunks up to 4,000 events, measuring on your hardware. This is a trial size. Save a checkpoint before a large pass. Cache mix results. Group loads by color only where wet stroke order permits.

Keep --serve open and drain stderr separately. Avoid shell deadlines around the whole session. Progress appears on stderr during sustained processing. ping reports gpu_memory in allocated and reserved bytes when available, or null. These are device allocator figures. Monitor system RAM as well. Increase concurrency only while throughput improves.

Use save_recording with a .json.gz path for compact storage and load_recording with that path to replay. Keep .pigment for plates. Verify the output before marking a job complete. Close stdin and wait for exit. Check the exit code and studio.log before diagnosing a crash.
