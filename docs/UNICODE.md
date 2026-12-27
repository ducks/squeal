# Unicode text in UTF8 databases

PostgreSQL 18.7 uses Unicode 16.0. Both unicode-normalization 0.1.24 and
unicode-properties 0.1.3 expose that version. Unit tests verify the two
pins. The unicode_version function reports the major and minor version.
unicode_assigned checks that each input character has a category other
than Unassigned, including private-use characters among assigned values.

~~~sql
SELECT normalize(U&'\0061\0308', NFC);
SELECT 'ⓑ' IS NOT NFKC NORMALIZED;
SELECT is_normalized('ä', 'NFD');
~~~

The default form is NFC. NFC and NFD use canonical composition and
decomposition. NFKC and NFKD additionally apply compatibility mappings.
The quoted function "normalize" takes a text form argument, as does
is_normalized. Invalid form names raise 22023. NULL inputs yield NULL.
The input limit for normalization and the output limit for normalize are
each 1 MiB. The predicate compares the normalized stream to its input.

U& strings support the default backslash escape, four hex digits,
a plus sign with six hex digits, surrogate pairs and doubled backslashes.
Custom UESCAPE delimiters and Unicode escaped identifiers are outside
this slice. C collation is available on text literals. Literal VALUES
tables in FROM use up to 16 UNION ALL arms with matching literal types per
column, optional table and column aliases and preserved duplicate rows.

## Verification

~~~sh
make lint test
cargo build --bin squeal
python3 tests/unicode_sql.py
~~~

The focused suite compares results, SQLSTATEs, Unicode 16.0 assignment
boundaries, parameter OIDs and prepared execution against PostgreSQL.
The original unicode SQL file ran with PostgreSQL 18.7 pg_regress
against an empty Squeal regression database. Its output matched
expected/unicode.out byte for byte, including Hangul composition at the
first and last syllables and the invalid trailing consonant boundary.
The SHA256 digest was
`4e4af084c9ef1cc16d58bea3e7ec3511f35ec071bfbfc04dfe87f47622c3df6b`.
