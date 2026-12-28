# Text SP-GiST

A text index maintains sorted row positions. Each common byte prefix
occupies a contiguous range. Equality probes skip shared prefixes and
narrow the range by the next byte until they reach a leaf or exhaust
the key. Bitmap scans recheck rows in heap order. Varchar domains use
the same index through their text comparison casts.

This implementation handles equality in the native byte ordering.
Physical page splits, locale-dependent ordering and prefix operators
remain outside this scope.

Run `cargo build --bin squeal && python3 tests/text_spgist.py` for 76
observations against PostgreSQL 18.7, including native restart.
The pinned standalone `pg_regress spgist` passed unchanged.
