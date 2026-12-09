# Borrowed single-table scans

Slice 013 profiles and reduces the allocation cost of ordinary table reads.
The baseline executor cloned every source row, then cloned those rows again
through the generic join path before evaluating WHERE. The retained Linux perf
capture shows vector/string cloning and allocator/free helpers dominating this
workload. These are actual samples from verified TCP queries, not estimates
based only on reading the source.

Single-table plans now borrow immutable rows from their catalog or retained
prepared snapshot. Projections still produce owned output values. Joins and
table functions retain their existing materialization paths, and owned joined
rows are still released as each candidate is consumed.

## Preserved behavior

- Candidate row and byte limits are checked before filtering and early LIMIT
  exits. Removing copies does not silently relax the logical work budget.
- LIMIT 0 skips source evaluation, as before. Filter, projection and OFFSET
  evaluation order remains unchanged.
- ORDER BY still evaluates all matching result expressions and sort keys before
  applying LIMIT. DISTINCT, stable ties and NULL ordering are unchanged.
- Prepared snapshots own their data. Borrowed scans do not read subsequent live
  writes or return borrowed values outside catalog ownership.
- WAL, checkpoints, durability settings and transaction locking are unchanged.

Five focused engine tests exercise these contracts, including exact candidate
byte bounds, unprojected payload accounting, late expression errors and snapshot
isolation. They preserve the existing executor contract, not a new claim about
all PostgreSQL evaluation-order behavior.

## Measurement

`scripts/profile-reads.py` seeds a real server, verifies three read workloads,
records user-space CPU samples with Linux perf, and retains raw data, reports
and binary hashes. Its instrumented elapsed time is not used as benchmark
latency. Perf is an optional profiling tool, available through
`nix-shell -p linuxPackages.perf`; the regular project shell supplies Python.

The benchmark accepts `--squeal-binary` for an alternate candidate and
`--baseline-binary` to run an isolated old binary alongside the candidate and
PostgreSQL. Use `--rounds 6` with a baseline: the three engines cycle through all
six order permutations. SQL, warmups, durable settings and row validation are
identical. All three servers must recover their acknowledged rows after SIGKILL.

Separate early before/after runs showed large shifts in PostgreSQL control
timings. Those artifacts remain available, but their raw speedup ratios are not
the acceptance evidence. The final comparison uses baseline and candidate in
the same balanced rounds; this reduces run-order bias without claiming an
isolated or noise-free host.

### Balanced results

Six rounds at each size, 100 measured queries per read workload per engine per
round, plus ten warmups. Values below are pooled nearest-rank p50 milliseconds.
The baseline and candidate were tested alongside the same PostgreSQL process
in each round. The candidate was faster on all three read workloads in every
round; the size of the improvement varied with host conditions.

| Rows | Read workload | Squeal before | Squeal after | PostgreSQL | Before / after |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1,000 | Point sequential scan | 0.278 | 0.108 | 0.088 | 2.58x |
| 1,000 | Filter + ORDER BY + LIMIT 20 | 0.401 | 0.235 | 0.214 | 1.70x |
| 1,000 | ORDER BY DESC + LIMIT 20 | 0.434 | 0.303 | 0.276 | 1.43x |
| 10,000 | Point sequential scan | 3.116 | 0.862 | 0.389 | 3.62x |
| 10,000 | Filter + ORDER BY + LIMIT 20 | 2.911 | 1.157 | 0.584 | 2.52x |
| 10,000 | ORDER BY DESC + LIMIT 20 | 3.619 | 2.168 | 1.231 | 1.67x |

These are fresh measurements, not comparisons against the previous day's
absolute latency. At 10,000 rows, process-tree PSS after the final read round
was 15.54 MiB for the baseline, 13.39 MiB for the candidate, and 29.22 MiB for
PostgreSQL. These are snapshots, not allocation totals or peak memory.

The write workload remains in the report to exercise unchanged durability and
recovery. Its timings were noisy and no write-speed improvement is claimed.
All final acknowledged rows survived SIGKILL/restart on all three engines.
Qualification passed 1,725 SQL differential statements, 195 Rust tests,
19 Python tests, 71 storage tests and the full wire/ActiveRecord checks.

Reproduce a paired run with a retained pre-change optimized binary:

```sh
nix-shell --run 'cargo build --release --bin squeal'
nix-shell --run 'python3 scripts/bench-compare.py --rows 10000 --rounds 6 --baseline-binary /path/to/squeal-before'
```

Raw samples, per-round ratios, profile hashes, build hashes and commands are
recorded in [milestone evidence](../evidence/milestones/013-read-execution-perf.json).

The after-profile identifies expression evaluation, byte-budget accounting and
result construction as remaining read costs. Sorting was a small fraction in
this workload, so this slice does not add a top-N heap. Whole-catalog durable
writes remain a separate performance problem requiring storage/recovery work.
