# Stored trigger definitions

Slice 1003 exposes tgenabled and tgisinternal for stored user
triggers. pg_get_triggerdef deparses row event triggers and simple
after-insert statement triggers. Other event and condition forms
still fail explicitly. Foreign-key enforcement remains separate
from the user trigger registry. Internal FK trigger rows and
inherited trigger metadata are outside this slice.

Seven new observations, 55 catalog link checks through restart,
and 21 row trigger checks agreed with PostgreSQL. Lint passed.

## Validation in nix-shell

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
cargo build --bin squeal
python3 tests/trigger_description.py
python3 tests/catalog_links.py
python3 tests/row_trigger_events.py
make lint
```

These checks cover a subset of create_index behavior. The full upstream
file remains unqualified.
