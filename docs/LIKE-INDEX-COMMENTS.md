# Transfer copied index comments by fresh relation identity

Both WAL layouts matched fifteen PostgreSQL observations covering ordinary
and primary indexes with comments included and excluded, including restart.
The copy associates each comment with its newly allocated index OID.
Only indexes supported by LIKE can be copied and comments cannot be
transferred independently of their index.

Inside nix-shell, run

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo build --bin squeal
python3 tests/like_index_comments.py
make lint
```

Lint passed. Full server units are tracked in the integration run.
