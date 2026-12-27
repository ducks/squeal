# Column metadata functions

`format_type(oid, integer)` resolves registered types, including arrays and
information schema domains. The modifier controls character lengths, bit
lengths, numeric precision and signed scale, and time and interval precision.
A NULL modifier preserves PostgreSQL's distinction between `character` and
`bpchar` and between `bit` and `"bit"`. Missing OIDs return `???`, zero returns
`-`, and a NULL OID returns NULL.

`col_description(oid, integer)` reads comments from the statement's relation
snapshot. Attribute zero selects the relation comment. Positive attributes
use one-based numbering. Missing entries and NULL arguments yield NULL.

`pg_get_expr(pg_node_tree, oid)` accepts a native, already deparsed default
from the catalog. A nonzero relation identity must still exist in the
snapshot. Missing relations and NULL arguments yield NULL. The internal
type uses OID 194. External tree input, durable tree columns, PostgreSQL
node deserialization and the three-argument overload remain unsupported.

## Evidence

`nix-shell --run 'cargo build && python3 -B tests/column_functions.py'`
passed 59 PostgreSQL 18.7 comparisons including casts, modifier handling,
extended text protocol, comment replacement, rollback and removal. The
harness also checks native rejection of durable tree columns.
`nix-shell --run 'cargo test column_functions'` passed the native expression
and relation identity test. These checks grant no upstream regression credit.
