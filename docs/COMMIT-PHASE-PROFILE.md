# COMMIT wall-time phases

The remaining ordinary-commit cost is predominantly the WAL sync call in the
instrumented measurement. Full checkpoints are a separate source of tail latency.
This slice measures those costs; it does not change storage behavior or settings.

## Method

The optional `commit-profile` Cargo feature adds monotonic phase timers to
durable publication. Normal builds contain neither profiling clocks nor phase
logging. Successful publications emit a sequence number, checkpoint flag, total
window duration and named phase durations to stderr. No SQL or row data is logged.

The window starts inside `Database::publish`, includes storage and replacing the
committed catalog (including dropping its old values), and ends before formatting
and writing the trace. It excludes transaction-state merges before publication,
protocol processing and response delivery. First-write row copying happens in
INSERT, outside COMMIT; the runner records BEGIN/INSERT/batch client times too.
`build_delta` combines append detection, changed-row staging and metadata cloning;
it is not a pure row-copy timer. Durations include scheduler delays and timing
bookkeeping, so sync wall time is not a measurement of device service time alone.

`scripts/profile-commit-phases.py` runs normal Squeal, instrumented Squeal and
PostgreSQL 18.7 in six balanced engine orders. Each round uses 100 transactions
of ten INSERTs, beside an unchanged background table. Squeal checkpoints every
16 commits. Actual WAL truncation classifies normal commits and independently
checks the instrumented checkpoint flag. Every successful measured transaction
must have exactly one contiguous trace, and normal builds must emit none.

Both Squeal builds keep identical checkpoint schedules. All engines validate
inserted values and recover both tables after SIGKILL. PostgreSQL retains fsync,
synchronous_commit and full_page_writes; its observed wal_sync_method is
`fdatasync` and checkpoint_timeout is `5min`. Its internal phases/checkpoint
events are not instrumented. Client-visible COMMIT is the PostgreSQL control.

Phase shares use summed phase durations divided by summed publication windows.
Medians are reported independently and must not be added together. The normal
binary measures profiling overhead, including trace log output outside the timed
window. This is a shared, unpinned local host, not a production capacity result.

## Results

Client COMMIT medians in milliseconds, with 600 transactions per engine at each
size. Each Squeal run contains 563 ordinary commits and 37 checkpoint commits.

| Background rows | PostgreSQL, all | Normal Squeal, ordinary | Normal Squeal, checkpoint | Profiled Squeal, ordinary |
| --- | ---: | ---: | ---: | ---: |
| 1,000 | 0.239 | 0.544 | 2.519 | 0.657 |
| 10,000 | 0.236 | 0.547 | 4.717 | 0.645 |

At 10,000 rows, normal Squeal's all-commit mean is 0.839 ms, versus
PostgreSQL's 0.244 ms. Checkpoints explain the tail spikes, but ordinary commits
still have a substantial gap. Ordinary timings barely change with background
table size; full checkpoint encoding does grow.

The instrumented 10,000-row ordinary publication window averages 513 microseconds:

| Phase | Mean microseconds | Share of summed window time |
| --- | ---: | ---: |
| WAL sync | 457.87 | 89.23% |
| Publish and drop previous catalog | 15.01 | 2.93% |
| Validate | 12.21 | 2.38% |
| WAL write | 10.71 | 2.09% |
| Build delta | 7.57 | 1.47% |

At 1,000 rows, WAL sync accounts for 89.74% of the ordinary window. In the
10,000-row checkpoint window, encoding averages 1.501 ms (32.61%), checkpoint
sync 1.020 ms (22.17%), and the other sync calls add further waits.

Profiling has observable overhead: ordinary client medians rise about 18% at
10,000 rows and 21% at 1,000 rows. These phase shares describe the instrumented
build, not exact normal-build shares. They identify the leading measured wait;
they do not prove which filesystem or scheduling mechanism causes its duration.

Qualification passed 207 Rust tests in each build, 22 Python tests, 78 storage
checks and seven transaction checks, plus normal/profile Clippy. Both measured
sizes recovered acknowledged values in all three engines after SIGKILL. SQL
differentials, ActiveRecord and the whole upstream schedule were not rerun for
this instrumentation-only slice; their prior coverage is unchanged. Process
crashes do not establish power-loss durability.

[Milestone evidence](../evidence/milestones/017-commit-phase-profile.json)
records commands, hashes, compact distributions and the retained raw report paths.

## Next investigation

Measure the WAL sync path, including `sync_all()` versus an appropriately
qualified data-sync strategy and WAL file growth/preallocation. PostgreSQL's
configured `fdatasync` method is an observed difference, not proof that changing
one call will close the gap. Any change must preserve acknowledged-data recovery
and filesystem durability requirements.

Investigate checkpoint policy separately for tail latency. Current Squeal does
a synchronous full checkpoint every 16 commits, unlike PostgreSQL's observed
five-minute timeout. Reducing repeated CPU scans is no longer the leading
ordinary-commit target in this profile. No durability setting is relaxed here.

```sh
nix-shell --run 'cargo build --release --bin squeal'
nix-shell --run 'cargo build --release --features commit-profile --bin squeal --target-dir target/commit-profile'
nix-shell --run 'python3 scripts/profile-commit-phases.py --rows 10000 --output-dir evidence/runs/my-commit-phases'
```
