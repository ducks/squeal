# Native hstore codecs

The independent Rust codec implements hstore text input/output, binary
receive/send, canonical key ordering and validated serialization. It currently
compiles under tests only. SQL type binding, extension installation, catalog
dependencies, wire integration and durable table storage are still pending.
CREATE EXTENSION remains unsupported and the full Discourse dump stays blocked
at line 33.

The codec keeps a sorted list of unique string keys with optional string values.
Ordering uses UTF-8 byte length, then bytes. Text output quotes and escapes keys
and non-null values. Quoted NULL remains a string, while case-insensitive
unquoted NULL is a null value. Binary lengths count bytes, not characters;
negative value lengths mean null, while negative key lengths are invalid.
Truncated messages, trailing bytes, invalid UTF-8 and NUL are rejected.

Input is bounded to 1 MiB and 16,384 pairs before duplicate elimination. The
canonical binary representation must also fit 1 MiB. Exceeding these deliberate
Squeal bounds returns 54000. They are smaller than PostgreSQL's allocation limits.
Rendered text can exceed the binary input limit because of escaping.
Persisted representations must already be canonical: unsorted/duplicate keys,
NUL and excessive size are rejected rather than silently repaired.

Duplicate input keys retain the first value. PostgreSQL's duplicate survivor is
not a portable guarantee; the selected duplicate probes match this pinned build.
No general hstore ordering operator or index behavior is claimed by key sorting.
Error SQLSTATEs are compared; exact diagnostic text is not yet qualified.

After installing the pinned reference hstore module as described in
[the reference contract](HSTORE-CONTRACT.md), run:

```sh
nix-shell --run 'make test-hstore-codecs'
nix-shell --run 'make lint test'
```

The reference generator sends text/binary prepared parameters to a fresh real
PostgreSQL server and records canonical output, send bytes and SQLSTATEs. Rust
compares its codec against those generated observations. Raw wire events remain
in the JSON. The external-reference test is explicitly ignored in ordinary unit
runs and required by the dedicated target; it fails if its reference file is
missing. Native unit tests separately exercise round trips, invalid stored
representations, resource limits and exhaustive short text inputs.

This establishes reusable value behavior, not SQL compatibility or crash
recovery. Next integrate the type with catalog identities, binding, prepared
parameters/results, defaults, COPY and storage validation, then implement real
transactional extension state and dependencies.
