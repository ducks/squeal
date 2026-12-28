# Named VALUES inputs

A single named VALUES expression with column labels can feed a SELECT
directly or through nested derived scans. It uses the literal-only VALUES
binder, with a limit of 512 rows. Joins, recursive references and repeated
scans are outside this path.

Run `cargo build && python3 tests/values_cte.py` in nix-shell. Four cases
compare labels, output types and rows with PostgreSQL, including 300 bit
literals projected through an OFFSET subquery and floating point conversion.
