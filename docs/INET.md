# Network addresses

Slice 011b12 adds inet (OID 869) and its executable inet_in input routine
(OID 910). Values retain IPv4 or IPv6 addresses and a prefix length. Host bits
are preserved even when the mask is shorter than the address. This is a typed
value, not a text column or a masked network-only address.

Input follows PostgreSQL's IPv4 abbreviated forms when an explicit prefix is
present, decimal octets and IPv6 compression/embedded IPv4 rules. Output uses
canonical IPv4/IPv6 spelling. Normal output omits full /32 and /128 masks;
casts to text and varchar retain those masks, matching PostgreSQL's separate
network_show behavior. Casts to name use ordinary output. Whitespace, zone IDs
and hostnames are invalid input, not DNS lookups.

Ordering compares address family, common network-prefix bits, mask length,
then host bits. This differs from plain byte or string sorting. IPv4 sorts
before IPv6. Existing comparisons, DISTINCT and conditional expressions use
that same order and NULL semantics.

Binary values contain family, mask, historical cidr flag, address length and
network-order bytes. Input ignores the historical flag like PostgreSQL; output
writes zero. Malformed headers, masks and lengths fail without accepting partial
values. Text COPY applies the normal typed decoder and atomic batch rules.
Catalog and parameter validation reject invalid persisted or internal values.
The fixed address representation is charged conservatively against value budgets.

CIDR, subnet containment operators, network arithmetic and network functions
remain unsupported. This slice does not qualify the full Discourse import or
boot. The ISC parser/formatter license is retained in src/server/sql/inet.rs.

## Validation

```sh
nix-shell --run 'make test lint test-sql'
nix-shell --run 'make test-storage test-extended-wire test-named-wire test-transactions'
nix-shell --run '/home/ducks/discourse/bin/discourse-env make test-activerecord'
```

Tests compare independent PostgreSQL text/cast/order behavior, every IPv4/IPv6
mask length in binary parameter/result conversations, malformed binary SQLSTATEs,
and psql COPY. Storage checks recover addresses, masks and NULL from both WAL
and checkpoints. Actual ActiveRecord reads and prepared IPAddr binds use the
existing PostgreSQL adapter.

Qualification passed 1,296 exact SQL comparisons (76 new inet cases),
328 exact inet wire conversations, nine malformed binary SQLSTATE checks and
two malformed UTF8 SQLSTATE checks. The latter checks do not claim complete
diagnostic parity. Unit tests (117 Rust, 15 Python), storage (35), extended wire
(23), named wire (18), transactions (7) and actual ActiveRecord checks pass.
Recovery also rejects invalid families, masks and IPv4 padding even when a
corrupted WAL record has a valid checksum.

See [qualification evidence](../evidence/milestones/011b12-inet.json) for exact
counts and remaining limitations. The whole upstream suite is not rerun here;
its score remains 2/235.
