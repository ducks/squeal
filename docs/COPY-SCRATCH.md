# COPY scratch files

Squeal denies server file writes by default. For a trusted local session,
use `--copy-scratch-dir /absolute/directory` with a dedicated directory
separate from the read-only import directory. Every connected session
shares this access. Keep other writers and sensitive files out.

~~~sql
COPY (SELECT 42, 'hello, world'::text) TO '/srv/scratch/demo.csv' WITH (FORMAT csv);
CREATE TABLE imported (id int, label text);
COPY imported FROM '/srv/scratch/demo.csv' WITH (FORMAT csv);
COPY imported TO '/srv/scratch/items.csv' WITH (FORMAT csv, HEADER);
COPY (SELECT * FROM imported ORDER BY id) TO '/srv/scratch/sorted.csv';
~~~

Tables and SELECT queries share the STDOUT encoder. The filename extension
does not choose the format. The last example writes tab-separated text.
CSV accepts one-byte QUOTE and ESCAPE characters. ESCAPE defaults to QUOTE.
Within quoted fields the encoder prefixes either character with ESCAPE.
Unquoted fields retain literal escape characters.

Only direct, non-hidden names ending in .csv are accepted. The server
creates up to 32 files with exclusive creation and mode 0600. It holds
the directory and file descriptors until shutdown. Reads and subsequent
writes verify the file identity and reject extra links. Each file holds
at most 8 MiB. File writes survive transaction rollback. I/O failures
can leave a partial file. A restart leaves files in place and removes
the server's permission to reopen them through this option.

The regression runner grants this capability inside the run's fresh
results directory. It keeps the pinned source tree read-only. The
differential test in tests/copy_export.py compares exact bytes and
exercises path denial, replacement, restart and transaction failure.

## Table and text output verification

The PostgreSQL 18.7 comparison matched 32 file observations and 45 wire
and psql observations. They cover temporary tables, reordered columns,
embedded line endings, header names, custom quotes and escapes, text
queries, invalid options and output command tags. All 15 encoding
round trips and all three focused Rust tests passed. Scratch checks rejected attempts to use disabled
access, pre-existing destinations, symlinks and paths outside the directory.

~~~sh
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2 nix-shell --run 'cargo build --bin squeal && python3 tests/copy_export.py'
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2 nix-shell --run 'for t in copy_stdout copy_roundtrip copy_directory copy_csv copy_returning; do python3 tests/$t.py || exit 1; done'
TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=2 nix-shell --run 'make lint && RUST_MIN_STACK=8388608 cargo test --bin squeal copy_export'
~~~

Binary output and custom delimiters remain unsupported. These checks
measure export behavior separately from the full upstream COPY script.
