# LATIN1 and EUC_JP conversion

`crate::sql::encoding::convert(bytes: &[u8], name: &str)` returns a UTF-8
String or SqlError. SQL `convert_from` uses the same path. This change
covers decoding only. The caller supplies the source encoding and any
COPY line context.

LATIN1 and ISO-8859-1 preserve every nonzero byte as its Unicode code point,
including the C1 controls. EUC_JP first checks ASCII, JIS X 0201 kana,
JIS X 0208 pairs and JIS X 0212 triples across the entire source.
Malformed input returns 22021 before any mapping lookup. Characters
without a UTF-8 mapping return 22P05.

The decoder uses encoding_rs with PostgreSQL 18.7 adjustments from
`src/backend/utils/mb/Unicode/euc_jp_to_utf8.map`. The vendor rows F9 to FC
and the triple 8F A2 B7 are unmapped. The triple 8F A2 C3 maps to U+FFE4.
Extension rows 8F F3 and 8F F4 supply 106 additional characters. See
`src/server/sql/encoding/COPYRIGHT` for the mapping license.

## Validation

After building the server in the Nix shell, run
`python3 tests/copy_encoding_conversion.py` and `python3 tests/euc_kr.py`.
Binary parameter and result comparisons with PostgreSQL 18.7 matched the
following counts, including diagnostics for LATIN1 and EUC_JP.

| Encoding | Mapped | Rejected |
| --- | ---: | ---: |
| LATIN1 | 255 | 1 |
| EUC_JP | 13,324 | 4,538 |
| EUC_KR pairs | 8,227 | 609 |

Additional queries cover truncated and invalid input, NULLs, mixed character
widths and encoding aliases. Interpreting the UTF-8 bytes for あ as EUC_JP
reports `invalid byte sequence for encoding "EUC_JP": 0xe3 0x81`.
