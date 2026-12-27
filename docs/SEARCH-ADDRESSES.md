# Dotted hosts and email addresses

The search tokenizer can retain an ordinary dotted host or email address
as a single lexeme. PostgreSQL 18.7 emits the same lowercased address for
simple and English search. For example, the English vector of
`Contact person-2@forum.example.org or PERSON-2@FORUM.EXAMPLE.ORG!`
contains the address at positions 2 and 4.

The recognizer accepts hosts up to 253 ASCII bytes with labels of at most
63 bytes. Each label contains alphanumeric components separated by single
hyphens. The final label has at least two letters and only letters. The
optional local part allows alphanumeric components separated by a dot,
hyphen or underscore, up to 64 bytes. A terminal sentence period stays
outside the address. Numeric exponents at the start of a token or host,
ports, URL paths, plus addressing and internationalized characters are
outside this slice. These limits bound the parser independently of the
maximum search text length.

The standalone Rust test passed for positive boundaries, malformed
components, excessive lengths and unsupported continuations. PostgreSQL
reference runs confirmed positions for the 14 sample strings under both
configurations. The integration suite compares these 28 observations and
two prepared results with the shared tokenizer.

~~~sh
cargo test --bin squeal addresses_require_complete_tokens
cargo build --bin squeal
python3 tests/search_addresses.py
~~~
