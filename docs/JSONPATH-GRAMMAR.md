# JSONPath input and output

Run `cargo build --bin squeal && python3 tests/jsonpath_grammar.py && python3 tests/jsonpath_encoding.py` in the Nix shell with the pinned PostgreSQL 18.7 reference built.

The grammar comparison covers 223 scalar casts from the unchanged upstream file and seven additional cases for precedence, filters, modes and scope. It compares result frames or SQLSTATE, message, detail, position and hint. The encoding comparison covers 113 observations including binary I/O and recovery.

The parser retains precedence and predicate context during rendering. It bounds recursion and expression steps and checks growth during rendering. Regex validation uses the available text matcher and does not implement every PostgreSQL regex feature. Path evaluation and table functions are outside this slice. Whole-file compatibility requires a separate pg_regress run.
