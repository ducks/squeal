# Literal column defaults

Slice 011b17 stores bounded literal defaults, explicit casts and unary signs as
schema metadata. INSERT can request defaults with `DEFAULT VALUES`, individual
`DEFAULT` fields, or omitted columns. COPY's omitted columns use the same defaults.
An explicit SQL NULL bypasses a default and still obeys NOT NULL constraints.

Validation and evaluation are separate. Unknown string literals are converted
to their base type during CREATE, so `int DEFAULT 'bad'` is rejected immediately.
Assignment typmods and typed casts remain deferred: `varchar(2) DEFAULT 'long'`
allows CREATE but fails when used. An explicit `::varchar(2)` cast instead
truncates. A supplied value bypasses an unusable default. The implementation
does not execute arbitrary default expressions while loading schema metadata.

COPY validates constant immutable conversions before accepting data, even for
an empty stream. It stops early evaluation at stable conversions such as typed
text-to-timestamp input; those run only when a row needs the default. Session
formatting is used when evaluating timestamp-to-text defaults.

Stored defaults use a flat typed literal plus bounded conversion steps. Recovery
validates their structure and types without running deferred conversions, so a
valid schema can retain a default that fails when used. Default metadata counts
toward memory limits and prepared schema validation. Older catalogs without
default metadata remain readable.

Conversion chains are limited to 64 steps. Catalog and prepared-default expansion
accounting use the existing 32 MiB budgets, including typed payloads. Stored
default comparison preserves representation differences such as JSONB numeric
display scale when validating prepared schemas.

## Scope and qualification

Follow-up [sequence defaults](SEQUENCE-DEFAULTS.md) adds bounded nextval defaults
for INSERT. Its effectful execution and COPY restrictions are documented separately;
the original literal-only qualification below remains historical evidence.

Functions, arithmetic expressions, unquoted decimal numeric literals, transaction
timestamps, UUID generation, sequences, ALTER TABLE defaults and default catalog
introspection remain separate work. This is not full import support for the
captured schema's 1,073 defaults. In particular, 366 sequence defaults, 14 current
timestamps, one UUID call and 21 decimal literal defaults still need other slices.

Successful SQL and protocol checks compare exact output against PostgreSQL18.7.
Failure checks compare SQLSTATE and primary message separately. Prepared default
conversion failures can occur during PostgreSQL Bind planning versus Squeal
Execute; those are reported as a phase gap, not exact protocol matches.

```sh
nix-shell --run 'make lint test'
nix-shell --run 'cargo build --bin squeal && python3 tests/sql_differential.py --defaults-only'
nix-shell --run 'make test-sql'
nix-shell --run 'make test-storage test-wire test-extended-wire test-named-wire test-settings-wire test-transactions'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

See [the milestone evidence](../evidence/milestones/011b17-column-defaults.json)
for counts, commands and artifact hashes. Full Discourse import/replay/boot remain
unqualified; the whole-file upstream score remains 2/235.
