# Machines

The Windows desktop is available for local work. Use the T14 only during school breaks and ask again when a new term starts.

Before starting helpers or a long run, check each linked machine with `t3_environment_read` (cpuCount, cpuUsedPercent, pressure, memoryAvailableGb). Pick the least loaded capable host, preferring the Mac for portable work. Count busy workers and build jobs against physical host capacity. Mac has 10 cores, hifumi 8 threads and anzu 4 cores shared with its brain VM. If Mac pressure is severe or free memory is below 4 GB, route the next portable job to hifumi or anzu. Record the machine for each measurement and keep Mac and Windows baselines separate.

Mac mini: Apple M4, 16 GB, T3 environment `1c8bda08-8d37-46d5-b2c8-7d479b141e58`, `ssh nevi@mac-mini` (Tailscale), repo `~/osu-rs`, worktrees in `~/wt/<name>` (link data with the same five symlinks as hifumi's `~/explore/link-data.sh`, golden files copied), `CARGO_TARGET_DIR=$HOME/cargo-target-<name>`, sccache on, passwordless sudo, Xcode 27.2 with `xctrace`. osu-app builds and runs natively there (Metal, CoreAudio); its speed numbers get their own baselines.
