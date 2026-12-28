# Network operators

IPv4 and IPv6 arithmetic uses the address width and preserves mask length.
Subtraction between addresses returns a signed bigint. Operations check
address family and overflow before producing a value.

Network comparisons use the existing inet ordering. CIDR input passes through
the network validator before use as an address. Setting a CIDR mask clears
host bits. Setting an inet mask retains them. Prefix tests and inet_merge
work at bit granularity for both address families.

Run python3 tests/inet_operators.py after building squeal. It checks values,
output type OIDs and error codes against PostgreSQL. Network-specific index
planning is separate.
