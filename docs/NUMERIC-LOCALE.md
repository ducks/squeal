# Numeric locale

Session settings now retain the selected C or POSIX spelling for
`lc_numeric`. Both names select the same decimal point and grouping
conventions. Other locale names are rejected with 22023. Squeal does
not change the process locale or load host-specific locale definitions.

```sh
TMPDIR=/tmp nix-shell --run 'make test-settings-wire'
```

The wire checks cover independent sessions, SET LOCAL, commit, rollback,
invalid values and RESET. The set_config comparisons check POSIX and reset
against PostgreSQL 18.7. That suite previously expected a single named
schema to fail. It now compares that supported search path and its SHOW
result with PostgreSQL and exercises the existing two-schema limit separately.

All settings-wire targets passed, including 19 direct wire tests. Other
numeric locales and host locale discovery remain unsupported.
