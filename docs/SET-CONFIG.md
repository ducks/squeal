# Session configuration function

`set_config(text, text, boolean)` uses the same session settings and transactional
frames as SET. The supported shape is one standalone SELECT call, optionally
qualified with pg_catalog or given a result alias. Arguments can be literals or
parameters. General expressions, casts, FROM, WHERE, multiple projections and
other SELECT clauses remain unsupported. This is a bounded function plan, not a
special case for dump text or a route around setting validation.

Parse determines parameter types and the text result column. Bind validates
values without assigning settings. Execute applies the setting and returns its
current canonical value. The exact UNICODE encoding alias remains preserved.
A NULL name raises 22004; a NULL value resets to the session default; a NULL scope
means false. True means local to the current command transaction or explicit
transaction. Unlike SET LOCAL outside BEGIN, the function does not warn: even a
standalone SELECT has a command transaction.

Session assignments survive commit, local assignments expire at commit, and
rollback or a later error restores the earlier state. Extended local assignments
last until Sync. Settings are private to each connection. These paths use the
existing transaction machinery and do not introduce a second settings store.

Unsupported settings and values still fail explicitly. In particular, an empty
search_path remains unsupported, so the unchanged Discourse dump is still blocked
at line 16. General SQL function evaluation with side effects is separate work.
Parameter type combinations outside text/text/boolean are also rejected explicitly.

Reference source: PostgreSQL 18.7 `src/backend/utils/misc/guc_funcs.c`,
`set_config_by_name`, and transaction handling in `guc.c`.
The focused probe passes 51 simple-query comparisons and 27 extended protocol
comparisons. Five error checks compare SQLSTATE, primary message and transaction
status separately: Squeal does not send PostgreSQL's preceding RowDescription for
runtime SELECT errors. Complete raw normalized traces are retained for both
engines, and those checks are not counted as matching protocol frames. Multiple
statements in one simple Query message remain unsupported; rollback of multiple
commands is qualified through explicit blocks and extended protocol cycles.

Qualification command: `nix-shell --run 'python3 tests/set_config.py'`.

## Empty search path follow-up

See the [qualified PostgreSQL contract and implementation plan](EMPTY-SEARCH-PATH.md).

The present engine supports public objects and selected pg_catalog relations.
`RelationName::public_visible` treats unqualified names as public. Accepting an
empty path in settings alone would silently read or write objects PostgreSQL
cannot resolve. The follow-up must cover these actual lookup boundaries:

- SELECT sources and joins in `engine.rs`, snapshot selection and prepared rebind.
- INSERT, COPY, ALTER, DROP and sequence ownership targets, including the distinct
  3F000 error when CREATE has no target schema.
- Sequence function text names, default sequence references, and regclass casts.
- Regclass display and catalog helper functions that report object visibility.
- Enum type lookup in the parser, including unqualified names in parameter casts.
- Prepared statements parsed before a path change and portals already bound when
  the path changes. PostgreSQL invalidation/rebind timing needs reference probes.

Explicit public qualification must keep working. pg_catalog remains implicitly
visible when the configured path is empty. Built-in types/functions must still
resolve while unqualified user objects do not. Settings commit, local scope,
rollback and connection isolation must affect lookup, not merely SHOW output.

Qualify against real PostgreSQL with differently named tables, sequences and
an enum, plus interleaved simple and extended protocol operations. General
user-defined schemas and schema privileges remain separate gates. Do not claim
full namespace support merely because an empty path works.
