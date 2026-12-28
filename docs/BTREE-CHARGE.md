# B-tree metadata charge

The descriptor budget uses explicit field sizes so the baseline charge for
an old B-tree definition remains stable across Rust layout changes. An
explicit fillfactor adds one machine word. Run `make lint test` to check
the prior serialization and memory charge with the unchanged unit test.
