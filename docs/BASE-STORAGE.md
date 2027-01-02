# Base type storage defaults

ALTER TYPE SET changes the storage default for an unused variable-length
base type. Shell targets fail and a non-plain default cannot change to
PLAIN. The catalog persists the default, validates it on recovery and
invalidates type metadata after an alteration. Existing public columns
and fixed-width targets are outside this slice.

Use a Nix shell with CARGO_INCREMENTAL=0 and CARGO_PROFILE_DEV_DEBUG=0

```sh
cargo build --bin squeal
python3 tests/base_storage.py
python3 tests/base_int_storage.py
make lint
```

PostgreSQL 18.7 matched 11 storage default observations per layout,
including recovery, plus the existing 54 base storage checks per layout
and checkpoint configuration. The tests cover catalog metadata. They
do not establish physical TOAST compression support for custom types.
