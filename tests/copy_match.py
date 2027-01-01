"""Check COPY header fields, diagnostics and atomic imports against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query
from copy_directory import check
from copy_encoding import result
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    records = []
    with closing(NamedClient(port)) as c:
        def load(columns, options, content, code=None):
            sql = f"COPY ledger{columns} FROM STDIN {options}"
            c.send('Q', (sql + '\0').encode())
            initial = c.read_until({'G', 'E'})
            assert initial[-1]['tag'] == 'G', (sql, initial)
            for byte in content:
                c.send('d', bytes([byte]))
            c.send('c')
            records.append((sql, result(c.read_until({'Z'}), code)))

        records.append(check(c, 'CREATE TABLE ledger(a int, b int, c text)'))
        records.append(check(c, 'ALTER TABLE ledger DROP COLUMN c'))
        records.append(check(c, 'ALTER TABLE ledger ADD COLUMN c text'))
        records.append(result(query(c, 'COPY ledger TO STDOUT WITH (HEADER MATCH)'), '0A000'))
        records.append(result(query(c, 'COPY ledger FROM STDIN WITH (HEADER wrong_choice)'), '42601'))
        load('', '(HEADER MATCH)', b'a\tb\tc\n1\t2\tfoo\n')
        load('(c,a,b)', '(HEADER MATCH)', b'c\ta\tb\nbar\t3\t4\n')
        load('', '(HEADER MATCH, FORMAT csv)', b'a,b,c\n5,6,baz\n')
        load('(c,b,a)', '(HEADER MATCH)', b'a\tb\tc\nbad\t1\t2\n', '22P04')
        for header in [b'a\tb\t\\N', b'a\tb', b'a\tb\tc\td', b'a\tb\td', b'a\tb\t'+b'e'*110]:
            load('', '(HEADER MATCH)', header+b'\n7\t8\tbad\n', '22P04')
        load('', '(FORMAT csv, HEADER MATCH)', b'a,b,\n', '22P04')
        load('(a,c)', '(FORMAT csv, HEADER MATCH)', b'"a","c"\r\n7,ok\r\n')
        load('(a,c)', 'CSV HEADER', b'"ignored\nheader"\n8,yes\n')
        load('(a,c)', 'WITH (HEADER)', b'skip\n9\tyes\n')
        load('(c)', '(HEADER)', b'\\.\nignored\n')
        load('(a,c)', 'WITH (HEADER false)', b'10\tfirst\n')
        for data in (b'foo\\.', b'\\..'):
            load('(c)', '', b'one\ntwo\n'+data+b'\n', '22P04')
        records.append(check(c, 'ALTER TABLE ledger DROP COLUMN b'))
        load('(c,a)', '(HEADER MATCH)', b'c\ta\nfoo\t11\n')
        load('(a,c)', '(HEADER MATCH)', b'a\tc\n12\tfoo\n')
        load('', '(HEADER MATCH)', b'a\t........pg.dropped.2........\tc\n', '22P04')
        load('(a,c)', '(HEADER MATCH)', b'a\tc\tb\n', '22P04')
        records.append(check(c, 'SELECT * FROM ledger ORDER BY a'))
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-copy-match-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'store', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'COPY header observations matched PostgreSQL')
