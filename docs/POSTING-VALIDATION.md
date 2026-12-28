# Posting validation

A successful extraction proves that an exact posting vector matches the
indexed rows, column and partial equality predicate. Catalog clones share
the immutable vector and proof. An append changes the row snapshot token.
Posting mutations use copy-on-write. The proof holds a weak reference to
the vector, so a mutation detaches even with a single strong reference.
Index options and column compatibility are checked every time.

The cache holds no rows and serializes no validation state. Recovery
checks the original list of postings against the stored rows. Checkpoint,
WAL, fsync, checksum and row budget behavior remain in place.

## Validation

Run in the project Nix shell.

```sh
make lint test
cargo build --bin squeal
python3 tests/hash_indexes.py
python3 tests/gin_tsvector.py
cargo build --release --bin squeal
python3 tests/posting_validation.py /tmp/squeal-posting-base/target/release/squeal target/release/squeal
```

The first binary is built from a clean export of a4d8db4 with the same
release command. The benchmark creates fresh durable databases holding
10,000 rows with four hash indexes and a tsvector GIN index. After an
explicit checkpoint it times 32 individual commits on a separate table
including two automatic checkpoints. It alternates binary order across
three runs and checks the committed row count and a hash lookup.

## Measurements

Linux release medians for 32 commits, with server CPU measured from
`/proc` user and system ticks.

| Storage | Base wall | New wall | Base CPU | New CPU |
| --- | ---: | ---: | ---: | ---: |
| Disk | 1.817 s | 1.547 s | 0.930 s | 0.610 s |
| tmpfs | 0.839 s | 0.573 s | 0.820 s | 0.570 s |

For tmpfs prefix the same Python command with `TMPDIR=/dev/shm`. The
disk run had competing I/O, including a client timeout in an earlier
attempt. New disk times spanned 0.743 to 3.462 seconds. The tmpfs run
isolates processing costs while retaining WAL and checkpoint generation.
These are focused measurements. The full regression schedule was not
run here.

Unit tests cover invalidation on row replacement, append, posting
corruption and changed extraction options. Live hash and GIN tests exercise
restart and checksummed corruption across checkpoints and WAL records.
