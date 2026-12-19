# Hstore reference contract

This records PostgreSQL-only reference evidence from before implementation,
when CREATE EXTENSION hstore blocked the unchanged dump at line 33. No engine or
upstream pass credit is claimed for these reference probes. Subsequent native
implementation is documented in [hstore integration](HSTORE.md).

Build the pinned PostgreSQL reference first, then install its contrib module
into the same local prefix and run the probe:

```sh
nix-shell --run 'make build-reference'
nix-shell --run 'make -C .cache/reference/build/contrib/hstore -j2 && make -C .cache/reference/build/contrib/hstore install'
nix-shell --run 'python3 tests/hstore_reference.py'
```

The probe asserts 44 live SQL results/errors against PostgreSQL 18.7 with hstore
1.8. It covers transactional installation/removal, duplicates, table dependencies,
empty search_path, text values, nulls, lookup, containment, concatenation,
deletion, table storage and binary send output. It retains original wire events.
This is representative coverage, not the complete extension regression suite.

Observed details that matter for an independent implementation:

- Missing keys and keys with null values both fetch SQL NULL, but existence
  distinguishes them. defined returns false for a present null value.
- Unquoted NULL is case-insensitive; quoted "NULL" is a string. Empty hstore is
  valid, and the parser accepts a trailing comma after a complete pair.
- Output quotes keys and non-null values. Keys sort by byte length then bytes,
  as implemented by comparePairs in hstore_io.c.
- Concatenation replaces a matching left value with the right value.
- An unknown literal on the right of subtraction resolves to hstore. Deleting
  a text key requires the text overload; treating both forms alike is incorrect.
- Binary send uses network-order signed 32-bit pair counts and byte lengths.
  Null values use length -1. The probe checks send output, not binary receive.
- Installation creates real type/function/operator dependencies. DROP without
  CASCADE rejects dependent table columns. Transaction rollback restores a
  cascaded removal. Empty search_path hides the unqualified type.

Native implementation sequence:

1. Add a bounded Rust value with validated text and binary codecs. Qualify
   quoting/escaping, Unicode, duplicate keys, malformed binary input and resource
   limits against additional reference probes before integrating it.
2. Wire the type into binding, values, prepared parameters/results, COPY,
   defaults and persisted catalog validation. Test WAL/checkpoint recovery.
3. Implement extension registration, version/schema ownership and dependencies
   transactionally, with catalog reads reflecting actual objects. Installation
   must expose implemented behavior, not merely return a CREATE tag.
4. Implement required functions/operators with type resolution and SQL null
   semantics. Index operator classes, additional constructors/conversions and
   extension upgrades remain explicit gaps until independently qualified.
5. Re-run the unchanged dump, then address its next object. A passing hstore
   probe cannot establish full restore or actual Discourse boot.

The local PostgreSQL C module is reference tooling only. Squeal will not load it
or forward SQL to it. Source/module hashes and exact qualification commands are
recorded in evidence/milestones/011b57-hstore-reference-contract.json.
