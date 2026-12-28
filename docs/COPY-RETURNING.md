# Exporting writes

COPY can stream the RETURNING rows of an INSERT, UPDATE or DELETE using
the same bounded text and CSV encoders as SELECT. COPY holds the transaction
through the final frame. Missing RETURNING fails before allocating defaults.
Ordinary write restrictions, sequence semantics and file access rules apply.

Run `nix-shell --run 'cargo build --bin squeal && python3 tests/copy_returning.py && make lint test'`.
All 13 checks matched PostgreSQL, including empty output, CSV quoting,
rollback and duplicate keys. Unordered writes can return rows in a different
physical order after updates. Rule rewriting and additional trigger forms
remain separate work for copydml.
