"""Compare heap overflow allocation, DDL, rollback and recovery."""
from pathlib import Path
import re
import tempfile

from range_polymorphism import observe
from storage import ROOT, Server
from transaction_timeout_reference import reference


SIZE = "SELECT pg_relation_size(reltoastrelid) FROM pg_class WHERE relname='payload'"
POLICY = "SELECT attstorage FROM pg_attribute WHERE attrelid='payload'::regclass AND attname='v'"
TARGET = "ALTER TABLE payload SET (toast_tuple_target = {})"
INSERT = "INSERT INTO payload VALUES (repeat('z', 3000))"


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql'
    block = source.read_text().split('-- test substr with toasted text values')[1]
    sql = re.sub(r'--.*', '', block.split('-- test internally compressing datums')[0])
    yield from re.findall(r'[^\s;][^;]*;', sql)
    yield 'CREATE TABLE payload (v bytea)'
    yield 'ALTER TABLE payload ALTER v SET STORAGE EXTERNAL'
    yield "INSERT INTO payload VALUES (decode(repeat('ab', 20000), 'hex'))"
    yield SIZE
    yield 'DELETE FROM payload'
    yield SIZE
    yield 'TRUNCATE payload'
    yield SIZE
    yield 'DROP TABLE payload'
    yield 'CREATE TABLE payload (v text)'
    yield POLICY
    yield 'BEGIN'
    yield 'ALTER TABLE payload ALTER COLUMN v SET STORAGE EXTERNAL'
    yield POLICY
    yield 'ROLLBACK'
    yield POLICY
    yield 'ALTER TABLE payload ALTER COLUMN v SET STORAGE EXTERNAL'
    yield INSERT
    yield SIZE
    yield TARGET.format(4080)
    yield INSERT
    yield SIZE
    yield 'TRUNCATE payload'
    yield INSERT
    yield SIZE
    yield 'ALTER TABLE payload RESET (toast_tuple_target)'
    yield SIZE
    yield INSERT
    yield SIZE
    yield TARGET.format(127)
    yield TARGET.format(8161)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='external-storage-') as tmp:
        root = Path(tmp)
        checks = list(statements())
        restart = [POLICY, SIZE, 'SELECT length(v) FROM payload', 'TRUNCATE payload', SIZE,
                   INSERT, SIZE, 'ALTER TABLE payload ALTER COLUMN v SET STORAGE DEFAULT', POLICY]
        pg = reference(root)
        try:
            expected = list(observe(pg.port, checks + restart))
            assert [r[-1][0][0] for r in expected if r[-1]] == ['22011'] * 2 + ['22023'] * 2
        finally:
            pg.kill()
        actual = []
        for queries in (checks, restart):
            sq = Server(root / 'native', root)
            try:
                actual.extend(observe(sq.port, queries))
            finally:
                sq.kill()
        differences = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        assert not differences, differences
        print(len(actual), 'external storage comparisons matched PostgreSQL')
