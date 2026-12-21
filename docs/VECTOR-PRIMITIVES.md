# Native dense-vector values

The Rust DenseVector primitive implements pgvector 0.8.7's finite binary32
value representation. [Native vector installation](VECTOR.md) now connects it
to catalog-backed SQL types, prepared wire values and durable storage. The
unchanged Discourse dump now stops at CREATE FUNCTION, line 118.

Values retain 1 through 16,000 IEEE binary32 words. Validated deserialization
rejects empty/excessive dimensions and NaN/infinite words. SQL-style comparison
is lexicographic and treats positive/negative zero as equal, while serialization
and binary encoding preserve their distinct representations. Catalog
default/WAL change detection compares those representations, not SQL equality.

Text input is bounded to 1 MiB. It uses a private C numeric locale and direct
strtof_l conversion to avoid decimal-to-f64-to-f32 double rounding. Unlike scalar
float4 input, finite underflow to signed zero is accepted. Explicit NaN/infinity
and overflow are rejected. Whitespace, malformed syntax and dimension checks
follow the pinned reference. Embedded NUL is rejected by the primitive; SQL/wire
encoding validation remains responsible for its own diagnostic boundary.

Output uses the qualified shortest float32 formatter, always with shortest mode
regardless of session extra_float_digits. Binary format is a big-endian signed
16-bit dimension, a zero reserved word and four bytes per component. Decoding
checks header, dimension, expected dimension, reserved word, every component and
trailing bytes before returning a value. Retained-byte accounting reserves words
and worst-case decimal rendering together.

`make test-vector-primitives` starts the isolated pinned PostgreSQL/pgvector
reference and compares text results, exact binary words, SQLSTATEs, text error
messages/details and ordering. Seeded binary words exercise float32 formatting
and non-finite rejection. Rust tests separately cover maximum dimensions, input
bounds, invalid serialized values, signed-zero preservation and dimension checks.

No SQL type OID, catalog ownership, distance operators, arrays, sparse vectors,
index access methods or extension lifecycle is implied by this primitive.
The next work is catalog-owned vector/halfvec identities with explicit legacy
halfvec recovery, followed by actual extension installation and typed SQL/wire
qualification. See [the integration contract](VECTOR-EXTENSION-CONTRACT.md).
