# Write rules and COPY

CREATE RULE and DROP RULE operate on table metadata. Rules survive
restart and participate in transaction rollback. Each table can have one
rule per write event. Unconditional DO INSTEAD NOTHING suppresses ordinary
writes and prevents sequence allocation. COPY FROM bypasses rules.
COPY of a write checks whether rewriting would suppress the command,
add commands, replace it with a utility command or require conditional
execution before requesting a RETURNING projection.

This slice stores a restricted set of same-table actions and NOTIFY,
including a text inequality condition on a row field. Execution of
nonempty or conditional actions outside COPY raises an unsupported-feature
error. General query rewriting, chained rules and rule actions returning
rows remain unsupported.

Run `nix-shell --run 'cargo build --bin squeal && python3 tests/write_rules.py && make lint test'`.
The 24 paired checks cover restart, rollback, DELETE suppression, COPY errors
and restoration of normal writes after DROP RULE. Run the copydml profile
for upstream coverage of INSERT, UPDATE, DELETE, rules and trigger messages.
