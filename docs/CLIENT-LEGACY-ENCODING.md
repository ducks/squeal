# LATIN1 and EUC_JP clients

The server stores text as UTF-8. Simple queries may use LATIN1 or EUC_JP
through the startup parameter, SET, SET LOCAL or set_config. The session
reports canonical names in ParameterStatus and SHOW. RESET restores the
startup value. Conversion applies to incoming SQL, result bytes, column
names, notices and notifications. Unrepresentable diagnostic text falls
back to ASCII with question marks to keep the connection usable.

EUC_JP output uses a lazily constructed inverse of the supported PostgreSQL
mapping. The lowest code wins for duplicates. U+00A6 shares the representation
of U+FFE4. Invalid input returns SQLSTATE 22021 and missing mappings return
22P05. Autocommit checks RETURNING values before publishing writes. A failed
write may omit the RowDescription sent by PostgreSQL before its error.

Extended Parse, Bind, Describe, Execute and Close require UTF8 or UNICODE.
Other client encodings produce 0A000 and discard messages until Sync.
Use simple SET to switch back. COPY transcoding is handled separately.

## Verification

In the Nix shell, build the server and run `python3 tests/client_legacy_encoding.py`.
PostgreSQL 18.7 matched 35 LATIN1 and 37 EUC_JP simple queries. Checks
include startup aliases, raw result bytes, transaction boundaries, partial
results, invalid EUC_JP input and failed INSERT and DELETE RETURNING. The
failed writes compare the error and subsequent table state, excluding the
optional RowDescription. Native extended rejection and Sync recovery run
separately. The existing `tests/client_encoding.py` and `tests/set_config.py`
scripts use LATIN2 for unsupported encoding checks.
