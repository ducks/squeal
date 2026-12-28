# Whole rows in expressions

Unqualified names resolve to a column before a matching visible relation
alias. A row expression collects the range variable's fields in descriptor
order. The record renderer retains NULL and quotes delimiters and spaces.
The result uses the anonymous record descriptor. Named composite type
identity and projection of hidden system columns remain unsupported.

UPDATE and DELETE can bind scalar RETURNING expressions. SET, WHERE and
RETURNING share parameter inference. Evaluation sees replacement values
for UPDATE and deleted values for DELETE. Projection errors abort the write.

Run `nix-shell --run 'cargo build --bin squeal && python3 tests/whole_row.py && make lint test'`.
Twelve comparisons matched PostgreSQL, including a failed projection
followed by a read of the original rows.
