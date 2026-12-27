"""CSV input split across protocol frames and read from a file."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from copy_directory import check
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, data):
    records = []
    with closing(NamedClient(port)) as client:
        records.append(check(client, 'CREATE TABLE csv_rows(id int, v text)'))
        for content, code in [
            (b'', None),
            (b'1,\n2,""\n3,"a,b"\n4,"a""b"\n5,A"b,c"D', None),
            ('6,東京\r\n7,"line\nline"\r\n8,"cr\r\nlf"\r\n'.encode(), None),
            (b'9,\\N\r10,\\.\r11,\\t', None),
            (b'12,ok\n13,"unclosed', '22P04'),
            (b'12,ok\n13,too,many\n', '22P04'),
            (b'12,ok\n13\n', '22P04'),
            (b'12,ok\n13,bad\r\n', '22P04'),
            (b'12,ok\n13,\0\n', '22021'),
            (b'12,ok\n13,\xff\n', '22021'),
            (b'12,ok\nX,no\n', '22P02'),
        ]:
            client.send('Q', b'COPY csv_rows FROM STDIN WITH (FORMAT csv)\0')
            initial = client.read_until({'G', 'E'})
            assert initial[-1]['tag'] == 'G', initial
            for byte in content:
                client.send('d', bytes([byte]))
            client.send('c')
            events = client.read_until({'Z'})
            assert error_code(events) == code, (content, events)
            records.append((initial[-1]['body_hex'], code, events[-1]['status'],
                            [e['command'] for e in events if e['tag'] == 'C']))
            records.append(check(client, 'SELECT * FROM csv_rows ORDER BY id'))
        records.append(check(client, f"COPY csv_rows FROM '{data}/input.csv' WITH CSV"))
        records.append(check(client, 'SELECT * FROM csv_rows ORDER BY id'))
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-csv-') as temp:
        base = Path(temp)
        data = base / 'data_csv'
        data.mkdir()
        (data / 'input.csv').write_text('20,"new, value"\n21,"more"\n')
        pg = reference(base)
        try:
            expected = observe(pg.port, data)
        finally:
            pg.kill()
        db = Server(base / 'store', base, extra=['--copy-from-dir', data])
        try:
            actual = observe(db.port, data)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        db = Server(base / 'store', base)
        try:
            with closing(NamedClient(db.port)) as c:
                assert rows(query(c, 'SELECT * FROM csv_rows ORDER BY id')) == expected[-1][1]
        finally:
            db.kill()
        print(len(expected), 'CSV observations and restart matched PostgreSQL')


if __name__ == '__main__':
    main()
