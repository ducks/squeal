# Table row arguments for overpaid

The configured regression library must export overpaid. A strict function declaration takes a composite and returns boolean. At call time the live descriptor identifies salary by name, allowing different field positions. A NULL integer salary returns NULL. Non-null salaries compare against 699 as in PostgreSQL 18.7 regress.c.

The staged catalog binds inherited row types and includes point and name attributes. Transactional allocation reserves row type and function identities as a group so creation and recovery agree.

## Verification

Use the PostgreSQL 18.7 cache in
`TMPDIR=/tmp CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 nix-shell`.

```sh
cargo build --bin squeal
for f in overpaid_record reverse_name copy_binary_import
do
    python3 tests/$f.py || exit 1
done
sed '/^regress test_setup int8/,$d' scripts/focused-select.sh > /tmp/sqmisc.sh
echo 'regress test_setup misc' >> /tmp/sqmisc.sh
bash /tmp/sqmisc.sh target/debug/squeal
make lint
```

All 13 salary comparisons matched across restart. Three comparison suites, lint and test_setup passed. The unchanged misc replay matched overpaid creation and all six employee results.

## Limits

Only the configured regression module is accepted. Salary must be int4. Computed SQL row functions remain unimplemented in this slice.
