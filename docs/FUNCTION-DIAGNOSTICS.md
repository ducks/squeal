# Native function declarations

PostgreSQL accepts a library name and an optional link symbol in the
AS clause of a LANGUAGE C declaration. Either clause can come first.
The parser now consumes the pair before checking the language. Passing
a link symbol to a SQL function raises 42P13.

Squeal rejects native functions with 0A000 before reading the library
or registering any function. This leaves four failures in test_setup
for binary_coercible, expanded_record_identity, expanded_record_info
and expanded_record_field_text. Each requires the PostgreSQL backend
interface used by regress.so.
