# Generated column expressions

Run `make test-column-catalogs` inside `nix-shell`. The 65 column function
comparisons with PostgreSQL 18.7 include both pg_get_expr signatures,
a row-dependent pretty flag, nulls, ambiguous regproc input and mixed-case
identifiers. The catalog suite also compares 34 column observations per
storage layout and 13 collation observations.

The catalog snapshot carries both printed forms of generated integer
arithmetic. Pretty output removes redundant parentheses while keeping the
right operand grouped at equal precedence. Ordinary defaults use their
existing rendering. Other generation types, arbitrary PostgreSQL node
trees and PostgreSQL's raw adbin serialization remain outside this slice.
