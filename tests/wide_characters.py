"""Verify wide conversion against PostgreSQL, including malformed multibyte data."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from regress_module import MODULE
from storage import ROOT, Server
from transaction_timeout_reference import reference


def definitions():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/encoding.sql'
    sql = source.read_text()
    for stmt in sql[sql.index('CREATE FUNCTION'):sql.index('CREATE TABLE')].split(';'):
        if stmt.strip():
            yield stmt.strip().replace(":'regresslib'", f"'{MODULE}'")
    insert = sql[sql.index('CREATE TABLE encoding_tests'):sql.index('SELECT COUNT(test_encoding')]
    yield from (s.strip() for s in insert.split(';') if s.strip())


def statements():
    yield from definitions()
    expr = 'test_text_to_wchars(encoding, test_bytea_to_text(input))'
    yield f'SELECT {expr}, test_text_to_bytea(test_wchars_to_text(encoding,{expr})) FROM encoding_tests'
    for name in ('utf-8', 'SQL_ASCII', 'latin9', 'EUC_JIS_2004', 'WIN1252', 'windows-866',
                 'koi8-r', 'EUC_KR', 'SJIS', 'invalid', 'GB18030'):
        yield f"SELECT test_valid_server_encoding('{name}')"
    for name in ('UTF8', 'MULE_INTERNAL', 'EUC_JP', 'LATIN1'):
        for data in ('', '410042', '619aa04162', 'e6b0b4f09f9a80', '41428f'):
            source = f"test_bytea_to_text(decode('{data}', 'hex'))"
            wide = f"test_text_to_wchars('{name}',{source})"
            yield f"SELECT {wide}, test_text_to_bytea(test_wchars_to_text('{name}',{wide}))"


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='wide-characters-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port, statements()))
            assert not [r for r in expected if r[-1]]
            assert max(len(r[2]) for r in expected) == 56
        finally:
            pg.kill()
        sq = Server(root / 'native', root, extra=['--regress-module', str(MODULE)])
        try:
            actual = list(observe(sq.port, statements()))
        finally:
            sq.kill()
        diff = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        assert not diff, diff
        print(len(actual), 'wide character comparisons matched PostgreSQL including 56 upstream rows')
