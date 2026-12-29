# Binary SQL operators

Slice 250 adds transactional CREATE, ALTER and DROP of public binary operators.
The routines registry stores the implementing function OID, the two argument
types, reciprocal links, hash and merge eligibility and selectivity functions.
A forward reference creates a shell. Defining the peer fills the same OID.
Dropping a peer clears its backlinks. Dependencies prevent dropping a referenced
function. The catalog checks these invariants on recovery.

The supported signatures use boolean, integer, real, double precision and text.
The existing bigint comparisons and domain equality follow their own rules.
Execution uses the SQL implementation with its strictness and argument types.
Only public operators owned by the bootstrap user are supported. Session
authorization and SET ROLE have separate transactional state. Role switching
retains the existing limited set of allowed statements.

Planner attributes are catalog information. Squeal has no cost-based join
selection using these attributes. Only containment selectivity routines and
internal aliases with the corresponding PostgreSQL signatures are accepted.
Prefix operators, general schema resolution and general internal routines
remain outside this slice.

## Reproduction

Use the pinned Nix environment and PostgreSQL reference install.

```sh
make lint test
cargo build --bin squeal
python3 tests/operator_ddl.py
```

Run PostgreSQL 18.7 pg_regress with the pinned regression source as input and
expected directories, a fresh regression database, UTF8, C locale and UTC.

```sh
pg_regress --use-existing --dbname=regression --host=127.0.0.1 --port="$PORT" --user=squeal_regress --encoding=UTF8 --bindir="$BINDIR" --inputdir="$REGRESS" --expecteddir="$REGRESS" --outputdir="$OUT" alter_operator
```

The paired runs matched PostgreSQL 18.7 on 34 cases in
`python3 tests/operator_ddl.py`, 14 in `python3 tests/operator_links.py` and
16 in `python3 tests/relation_visibility.py`. The operator suite restarts the
Squeal server before rechecking metadata, calling operators and dropping them.
Both unchanged `alter_operator` and `drop_operator` matched upstream on fresh
databases with no setup script. The broader `create_operator` script still
requires prefix operators, additional builtin functions and object privileges.
