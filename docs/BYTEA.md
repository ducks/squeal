# Binary values

Slice 011b9 adds bytea (OID 17) with an executable byteain input routine and a
dedicated byte-vector value. Binary protocol and durable storage preserve every
byte, including zero and invalid UTF-8, while keeping NULL and empty distinct.

Text input supports PostgreSQL hex and traditional backslash/octal forms.
Hex whitespace is accepted between byte pairs, not inside them. The
transactional bytea_output setting selects hex (default) or escape rendering for
both row output and string casts. Binary output always carries the original
bytes. Ordering is lexicographic unsigned byte order, including shorter prefixes.

Explicit string casts and PostgreSQL 18's integer casts are supported. Integers
encode as 2/4/8 big-endian bytes. Bytea-to-integer conversion accepts up to the
target width, zero-extends shorter inputs, interprets full-width signed bits,
and rejects oversized input with 22003 even when leading bytes are zero.
These are explicit casts, not implicit integer/bytea assignment or comparison.

COPY uses its ordinary text decoder followed by bytea input, so backslashes
must survive both layers. The psql regression script covers this directly.
Catalog discovery advertises the implemented type and real input routine;
actual Ruby pg/ActiveRecord reads and binary parameter binds use them unchanged.

## Bounds and known gaps

Binary parameters retain the existing 1 MiB per-value limit and aggregate
parameter budget. Value accounting conservatively charges four bytes per byte
for worst-case escape output. Portal snapshots separately charge the retained
byte vector, so binary payloads cannot bypass the snapshot budget.

General bytea manipulation functions, concatenation and binary COPY are not
implemented. This slice does not qualify the full Discourse import or boot.

The new tests exposed an existing signed-integer-literal precedence difference:
`SELECT (-32768::int2)::bytea` fails with 22003 on PostgreSQL but succeeds on
Squeal because its parser folds the minus before the cast. A separate guard
records this without parity credit. Conversion comparisons use typed string
inputs to avoid conflating that parser bug with integer/bytea conversion.
Unary-sign/cast precedence is the next corrective slice.

## Validation

```sh
nix-shell --run 'make test lint test-sql'
nix-shell --run 'make test-storage test-wire test-extended-wire test-named-wire test-transactions test-settings-wire'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

Qualification passed 115 Rust tests, 15 Python tests, 1,129 exact SQL comparisons
(71 new), 1,036 exact bytea wire conversations and two persistent scripts.
Tests cover all 256 byte values in both wire formats and both output modes,
SQL casts/order/error diagnostics, settings rollback, psql COPY, real ActiveRecord
decoding and binds, snapshot/parameter limits, and byte-exact recovery through
WAL and checkpoints. Storage (32), simple wire (14), extended wire (23), named
wire (18), transactions (7) and settings (18) pass. The signed-literal guard
above is not parity credit. See [the evidence report](../evidence/milestones/011b9-bytea.json).
The whole upstream suite was not rerun; the score remains 2/235.
