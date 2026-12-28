# Parser stack depth

The expression parser handles nonword tokens in a separate frame. Nested
function calls can now reach the 64-level depth guard with normal test stack
settings. cargo test normalization_nesting_limit passed in debug mode.
