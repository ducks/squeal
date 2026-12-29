# SQL worker stacks

The correlated pg_class join in sanity_check overflowed a default Tokio worker
stack in the debug server. Both workers now reserve 8 MiB of stack each.
SQL depth limits still apply. The unchanged sanity_check script passed in a
fresh database using target/debug/squeal-regress run --reference-build
.cache/core-reference --engine squeal --server target/debug/squeal
--profile sanity_check.
