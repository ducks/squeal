# Identity-bearing halfvec descriptors

Halfvec's internal type now stores an OID and an optional dimension modifier.
Wire metadata reads the descriptor's OID. Removing a modifier preserves the
identity, and CASE/common-type resolution, comparisons and IN only combine
halfvec descriptors with matching OIDs. Casts between distinct halfvec identities
fail rather than silently rebuilding the bootstrap type.

This is the representation step toward catalog-owned vector types. OID 8000
is still the only registered halfvec type, and halfvec_in remains OID 8001.
New dynamic identities are not installed or exposed by this change. The existing
bootstrap type remains available; CREATE EXTENSION vector is still unsupported.

## Persistent compatibility

The old type encodings remain readable:

```json
{"Halfvec": null}
{"Halfvec": 2}
```

They decode as the legacy identity 8000. New writes carry identity explicitly:

```json
{"Halfvec": {"oid": 8000, "dimensions": 2}}
```

Stored half-precision value words are unchanged. Defaults and WAL change
detection still preserve signed zero at the representation level. Descriptor
decoding rejects invalid dimensions, invalid identity ranges and unknown object
fields. Catalog/default validation rejects unregistered identities even when
the surrounding record checksum is valid. Parameter and retained-expression
validation apply the same registration restriction, including typed NULLs.

Compatibility is forward recovery: this binary reads legacy stores and writes
the explicit descriptor. Older binaries do not understand new descriptors and
must not be used to reopen stores after new writes.

## Qualification and next step

The four frozen stores in `tests/fixtures/legacy-halfvec` are recovered without
regeneration. Tests verify old type/function OIDs, exact signed-zero binary
parameters/results, defaults, rollback and post-recovery writes across both WAL
layouts and checkpoint modes. Separate valid-checksum mutations test unknown
column/default OIDs in new records. Existing halfvec reference and broader
storage/SQL/client qualification cover unchanged observable behavior.

Next is actual catalog registration and ownership: explicit legacy-bootstrap
state, dynamic vector/halfvec identities, installation rollback and namespace
lookup. This descriptor does not yet satisfy those requirements or advance the
unchanged Discourse restore beyond vector at line 75.
