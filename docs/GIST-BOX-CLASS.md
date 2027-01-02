# Register native GiST box strategies and support functions

CREATE OPERATOR CLASS checks member numbers and resolves support signatures against the pinned catalog. A registered GiST method can own one default public box class matching the native search strategies. Method, class, family, strategy and support identities persist. Both WAL layouts matched ten observations, with reversed strategy ordering and removal after restart. Distance operators and alternate support routines remain unsupported.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/gist_box_class.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
