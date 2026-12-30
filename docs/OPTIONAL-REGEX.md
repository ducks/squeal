# Optional regex groups

A parenthesized group followed by a question mark consumes its entire
sequence once or skips it. The platform guard from infinite_recurse.sql
matches both ppc64 and powerpc64 strings. A comma prevents the match
from continuing into a later field.

~~~sql
SELECT 'PostgreSQL on powerpc64le-linux-gnu' ~ 'p(ower)?pc64[^,]*-linux';
SELECT 'ppc64-darwin, x86-linux' !~ 'p(ower)?pc64[^,]*-linux';
~~~

Optional groups may nest and contain quantified atoms, bracket classes
and Unicode literals. Group boundaries hold the index of the opposite
boundary. The predicate scan propagates the state before the group to
its end. The reverse replacement scan chooses the longest endpoint
reachable through or around the group. Both use iterative scans and
retain the existing 4096-byte pattern and 4,194,304-step work limits.

Repeated groups, alternatives inside groups and lookaround remain unsupported.
[Regular expression replacement](REGEXP-REPLACEMENTS.md) now expands
numbered captures and whole-match references. The existing ASCII class
syntax includes negated lists and ranges.

## Verification

Run in the Nix shell with PostgreSQL 18.7 installed.

~~~sh
make lint test
cargo build --bin squeal
python3 tests/optional_regex.py
python3 tests/query_regex.py
python3 tests/search_fields.py
~~~

The focused test checks the actual platform pattern, predicates on text
and name values, first and global replacements, malformed expressions
and both text and binary prepared queries. A Rust test exercises 1300
nested groups, ambiguous matches and the work limit.
