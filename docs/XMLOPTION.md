# XML mode configuration

Slice 011b53 is qualified. xmloption defaults to content and stores a real
session value, either content or document. Input is case-insensitive; prefixes,
whitespace-padded quoted values and other values fail with PostgreSQL's 22023
error and available-values hint. Assignment validates before changing state.

SHOW and set_config report the canonical lowercase value. SET LOCAL, rollback,
commit and resets use the existing transactional settings mechanism. The setting
is not advertised as a ParameterStatus field.

PostgreSQL uses this mode when implicitly parsing or serializing XML values.
Squeal does not yet implement the XML type, parser or serializer. XML casts remain
explicitly rejected in either mode. A future XML implementation must consume this
stored mode at the relevant parsing/serialization boundaries; setting support
alone is not XML compatibility.

The real PostgreSQL/Squeal probe is tests/xmloption.py. The focused probe passes 59 comparisons plus two explicit XML-cast rejection
checks. All 271 Rust and 22 Python tests pass; 2,074 SQL comparisons and all wire/transaction/ActiveRecord checks pass. The unchanged dump reaches line 20 on row_security. Full restore
and actual Discourse boot remain unqualified.
