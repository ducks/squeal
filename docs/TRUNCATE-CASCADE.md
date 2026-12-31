# TRUNCATE dependency traversal

Run `cargo build --bin squeal && python3 tests/truncate_cascade.py` and `make lint` in nix-shell.

All 29 observations matched and lint passed. The differential test compares PostgreSQL 18.7 with a fresh Squeal server. It exercises implicit primary key lookup, generated foreign key names, multiple blockers, cascade notice order, transitive truncation, rollback, mixed inheritance targets and inherited table cleanup. It also checks list partition errors and missing sequence error positions. The SQL checks rows and diagnostic fields including detail and hint.

DROP TABLE CASCADE expansion here covers inherited tables. Other external dependencies can still prevent a drop. This slice alone leaves trigger, sequence, partition and routine coverage open in the upstream file.
