# Smallint

011b3 adds real `smallint`/`int2` columns and expressions: signed values from
-32768 through 32767, OID 21, width 2. The captured Discourse schema contains
29 columns of this type. This removes their type-level blocker; it does not
qualify their surrounding defaults, constraints or schema import.

Text input shares PostgreSQL-compatible integer parsing, including radix
prefixes, separators, whitespace and syntax/range error precedence. `int2in`
(OID 38), `pg_input_is_valid` and `pg_input_error_info` use the same parser.
The immutable type catalog now advertises ten implemented types.

Mixed int2/int4/int8 comparisons and common-type expressions preserve PostgreSQL
coercion behavior. NULLIF preserves its first integer operand's width. Assignment
and explicit narrowing casts check the smallint range. Failed multirow INSERTs
remain atomic. Smallint-to-OID/regproc follows PostgreSQL's signed int4 bridge;
the reverse casts and direct boolean/internal-char casts fail even for NULL.

Extended protocol accepts inferred and supplied OID 21 parameters. Binary values
are signed two-byte network-order integers, with malformed widths rejected.
Stored catalogs and parameters reject out-of-range smallints, and committed
values survive process-crash recovery. Existing disk files remain readable;
older binaries cannot read new catalogs containing the Int2 type.

Validation uses independent PostgreSQL 18.7 SQL and wire comparisons, including
bounds, typed rows, text and binary encodings, metadata, inference, transaction
recovery and unsupported casts. No adapters or upstream fixtures are patched.

```sh
nix-shell --run 'make test lint test-sql'
nix-shell --run 'make test-wire test-extended-wire test-named-wire test-transactions test-storage'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

Integer arithmetic and the complete upstream int2 regression file remain outside
this slice. The whole-file score is still 2/235; application import remains open.

Validation passed 808 differential SQL statements (76 new), 52 new smallint
protocol conversations, two new scripts and all previous differential cases.
Also passed: 100 Rust tests, 15 Python tests, 23 crash/storage tests, 14 simple-wire,
23 extended-wire, 18 named-wire and seven transaction tests, lint, and the real
ActiveRecord operations probe. See `evidence/milestones/011b3-smallint.json`.
