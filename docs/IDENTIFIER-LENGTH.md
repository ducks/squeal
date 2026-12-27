# Identifier length

ActiveRecord checks the server limit when recognizing a sequence-backed
column. SHOW max_identifier_length returns 63, the width of the PostgreSQL
name type minus its terminating byte. This preset has no session state.
SET, RESET and set_config reject writes with SQLSTATE 55P02. RESET ALL
leaves the preset intact. General parser truncation of every overlong
identifier remains outside this setting.

Run `make test-default-storage-settings test-settings-wire` in the Nix
shell. The storage settings probe matches 59 comparisons including five
for this preset. A separate failed set_config comparison matches the error
code, message and ReadyForQuery. PostgreSQL sends RowDescription before
that error and Squeal omits it. The settings suite also exercises native
XML input in both modes separately from the reference build without libxml.
