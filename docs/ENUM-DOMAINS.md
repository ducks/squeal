# Enum domains

Public domains can restrict an enum using CHECK (VALUE IN (...)) with a
nonempty list of labels. The catalog stores the base type and allowed label
OIDs so a rename preserves the check. NULL passes. An unknown label fails
during base conversion, while a known disallowed label reports 23514 and
the generated check name. Other check expressions are unsupported.

Run `cargo build && python3 tests/enum_domains.py` inside nix-shell.
Nineteen observations compare casts, inserts, renaming, rollback and drops.
The comparison resolves the base enum OID on each server because user OIDs
depend on allocation order.
