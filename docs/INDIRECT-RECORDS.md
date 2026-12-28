# Indirect record values

The pinned regression module can register make_tuple_indirect(record).
Squeal checks the requested module path, symbol and signature. It borrows
fields outside a transient record, uses PGLZ for compressible text of at
least 2048 bytes and materializes an owned record at the value boundary.
The stored heap uses native Squeal values. Separate on-disk PostgreSQL
TOAST tables and alternate compression codecs remain unsupported.

The PL/pgSQL trigger interpreter accepts a row-preserving assignment from
a record function on NEW. It checks the returned descriptor and values
and rejects attempts to change them. The text and bytea substring forms
share substr's numeric slicing implementation. Bit and pattern matching
forms retain their existing paths.

Run `nix-shell --run 'cargo build && python3 tests/regress_module.py && make lint test'`.
All 75 observations matched PostgreSQL, including NULLs, repeated large
text, trigger invocation, multibyte character slicing and negative lengths.
Run the indirect_toast profile for the unchanged upstream SQL.
