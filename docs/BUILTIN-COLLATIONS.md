# Builtin text collations

C keeps ASCII casing. PG_C_UTF8 uses simple mappings and POSIX digit
semantics. PG_UNICODE_FAST allows case expansions and Unicode digits.
Column declarations and literal COLLATE expressions select the locale.
Builtin locale aliases on literals survive restart and rollback. Custom
aliases have no independent pg_collation rows and cannot be used to
declare stored columns. Collation propagation beyond these expressions
is incomplete. ICU and libc locale loading remain unsupported.

Run `python3 scripts/case_data.py` against the pinned source and then
`cargo fmt` to regenerate the exceptions to ordinary Unicode casing.
The tables come from PostgreSQL 18.7 unicode_case_table.h. Character
properties and contextual lowercasing use the Rust toolchain and
unicode-properties. Initcap uses contextual lowercase within words.

Case-insensitive regexes use the bounded Rust regex engine. Unicode and
POSIX property differences apply to standalone character classes.
Full PostgreSQL regular expression syntax remains outside this slice.

Run `nix-shell --run 'cargo build && python3 tests/builtin_collations.py && python3 tests/collation_catalog.py && make lint test'`.
The collate.utf8 profile requires a UTF8 database. Count only the complete
script with output from both builtin providers.

All 49 builtin collation checks matched after restart. The catalog check
matched 15 queries covering 137 types, and the unchanged UTF8 script passed
including the character-class and full case mapping sections.
