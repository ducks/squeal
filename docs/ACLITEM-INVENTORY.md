# ACL inventory assertion

The integrated run on 2a44d54c compared 183 type identities to PostgreSQL
but failed a Rust assertion that still expected 154 base types. Both
aclitem (1033) and its array (1034) are base types. The test now checks
both names and kinds directly and requires 156 base types.

Ran `make lint && RUST_MIN_STACK=8388608 make test` in the Nix shell.
490 Rust tests passed with six ignored, and 26 Python unit tests passed.
This change only affects tests. General ACL array input remains unsupported.
