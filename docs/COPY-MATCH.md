# Checking COPY headers

COPY FROM can skip the first logical record or compare its decoded fields
with the requested target columns. HEADER MATCH uses the prepared insert
mapping, including explicitly reordered columns. The record scanner tracks
quoted newlines, escapes and CRLF delimiters before counting fields. A
mismatch reports SQLSTATE 22P04, the column or count discrepancy and the
first line of input. Invalid option values and HEADER MATCH on COPY TO
fail before data transfer.

The 28 observations matched PostgreSQL 18.7, covering text and CSV headers,
invalid fields and counts, column drops, column order, malformed text end
markers and the resulting stored rows. The CSV, encoding, COPY OUT and
file suites matched 25, 35, 39 and 31 comparisons respectively. The file
suite also exercises COPY wire conversations, error rollback and restart.
All three decoder unit tests and lint passed. The custom CSV quote and
escape test covers the decoder. Option parsing for these characters is
part of the separate export slice.

```sh
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; cargo fmt && cargo build --bin squeal && python3 tests/copy_match.py && make lint'
TMPDIR=/tmp nix-shell --run 'export CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2; RUST_MIN_STACK=8388608 cargo test --bin squeal copy_input'
TMPDIR=/tmp nix-shell --run 'for t in copy_csv copy_encoding copy_stdout copy_directory; do python3 tests/$t.py || exit 1; done'
```

Input remains bounded to 8 MiB and 10,000 data rows. The entire input
undergoes encoding conversion before header validation. An encoding error
in later data can therefore take precedence over a bad header. Binary COPY
and custom null markers remain outside this slice. This comparison does
not claim a pass for the entire copy regression.
