# Conversion catalog

The PostgreSQL 18.7 descriptors cover all 128 built-in default conversions,
84 distinct C procedure identities and 42 canonical encoding names. The
generator checks shared properties such as namespace, ownership and
procedure argument vectors before emitting the inventory. Squeal resolves
the procedure names and OIDs without loading shared libraries.

`pg_encoding_to_char` maps encoding IDs to names. SQL `convert` requires a
registered conversion for distinct non-SQL_ASCII encodings and preserves
the common nonzero ASCII repertoire. Selected non-ASCII conversions use
the existing Squeal codecs, including Latin-1 to and from UTF-8. This does
not implement every alias, non-ASCII codec, direct C function call or
user-defined conversion. Unsupported codecs raise errors.

Regenerate and verify in the Nix shell with the pinned reference build.

```sh
python3 tests/bootstrap_catalog.py
python3 tests/conversion_catalog.py --write
cargo build --bin squeal
python3 tests/conversion_catalog.py
python3 tests/routine_languages.py
python3 tests/builtin_signatures.py
python3 tests/type_sanity.py
make lint
```

All 128 conversion rows and all 128 joined signatures matched, as did
the three unchanged SELECTs in the pg_conversion section of opr_sanity.
Checks include positive ASCII conversions across all registered pairs,
non-ASCII Latin-1 round trips, invalid encoding names, an absent conversion
pair and a zero byte. A native check confirmed explicit rejection of an
unsupported non-ASCII Windows-1252 conversion. The adjacent tests matched
684 built-ins, four user routines, five signature queries and 79 type
checks. These focused results give no full upstream file credit.
Strict lint passed.
