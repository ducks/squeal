# Three-argument varchar input for public base types

Resolve the declared input by its cstring, oid and integer argument
types. Match the corresponding internal output function and store the
variable-length text as UTF-8. Expose MAIN storage in pg_type for the
supported definition. The existing varchar length checker handles a
numeric length argument to the input function.

In a Nix shell with CARGO_PROFILE_DEV_DEBUG=0 and CARGO_INCREMENTAL=0 run

```sh
cargo build --bin squeal
python3 tests/varchar_base.py
python3 tests/point_widget.py
python3 tests/base_composite.py
make lint
```

PostgreSQL 18.7 matched ten varchar base observations, 11 widget checks
and 12 base composite observations per layout across restart. This
slice covers the declared MAIN storage metadata. Custom type binary
handlers, arbitrary storage combinations and physical TOAST behavior
remain outside this comparison.
