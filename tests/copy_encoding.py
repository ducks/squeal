"""COPY decodes input before text escapes or CSV parsing and identifies bad records."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from copy_directory import check
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def result(events, code):
    assert error_code(events) == code, events
    return ([e['command'] for e in events if e['tag'] == 'C'],
            [(e['fields']['C'], e['fields']['M'], e['fields'].get('W'))
             for e in events if e['tag'] == 'E'], events[-1]['status'])


def observe(port, data):
    records = []
    with closing(NamedClient(port)) as c:
        read = 'SELECT * FROM imported ORDER BY val'
        records.append(check(c, 'CREATE TABLE imported (val text)'))
        for spec, content, code in [
            ("WITH (FORMAT csv, ENCODING 'LATIN1')", 'あ\n'.encode(), None),
            ("WITH (ENCODING 'EUC_JP', FORMAT csv)", '"あ,い"\n'.encode('euc_jp'), None),
            ("WITH (ENCODING 'EUC_KR')", '한국\n'.encode('euc_kr'), None),
            ("(FORMAT text, ENCODING 'LATIN1')", b'caf\xe9\\t\\303\\251\n', None),
            ("WITH CSV ENCODING 'LATIN1'", b'"fa\xe7ade"\r\n', None),
            ("WITH (ENCODING 'UTF8')", '日本語\n'.encode(), None),
            ("WITH (FORMAT csv, ENCODING 'EUC_JP')", 'あ\n'.encode(), '22021'),
            ("WITH (FORMAT csv, ENCODING 'EUC_JP')", b'"a\nb"\r\n\xe3\x81\x82\n', '22021'),
            ("WITH (FORMAT csv, ENCODING 'EUC_JP')", b'"a\n\xe3\x81\x82"\n', '22021'),
            ("WITH (ENCODING 'EUC_JP')", b'a\rb\r\xff\r', '22021'),
            ("WITH (ENCODING 'EUC_KR')", b'abc\n\xff\n', '22021'),
            ("WITH (ENCODING 'UTF8')", b'a\nb\n\xc3\n', '22021'),
            ("WITH (ENCODING 'LATIN1')", b'a\nb\n\x00\n', '22021'),
        ]:
            c.send('Q', ('COPY imported FROM STDIN ' + spec + '\0').encode())
            initial = c.read_until({'G', 'E'})
            assert initial[-1]['tag'] == 'G', initial
            for byte in content:
                c.send('d', bytes([byte]))
            c.send('c')
            records.append(result(c.read_until({'Z'}), code))
            records.append(check(c, read))
        for options in ("encoding 'UTF8', encoding 'LATIN1'", 'format text, format csv'):
            records.append(result(query(c, f'COPY imported FROM STDIN WITH ({options})'), '42601'))
        for name, spec, code in [
            ('hiragana', "FORMAT csv, ENCODING 'EUC_JP'", '22021'),
            ('hiragana', "FORMAT csv, ENCODING 'LATIN1'", None),
            ('latin', "ENCODING 'LATIN1'", None),
        ]:
            sql = f"COPY imported FROM '{data}/{name}' WITH ({spec})"
            records.append(result(query(c, sql), code))
            records.append(check(c, read))
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-copy-encoding-') as temp:
        base = Path(temp)
        data = base / 'input'
        data.mkdir()
        (data / 'hiragana').write_bytes('あ\n'.encode())
        (data / 'latin').write_bytes(b'na\xefve\n')
        pg = reference(base)
        try:
            expected = observe(pg.port, data)
        finally:
            pg.kill()
        db = Server(base / 'store', base, extra=['--copy-from-dir', data])
        try:
            actual = observe(db.port, data)
            with closing(NamedClient(db.port)) as c:
                check(c, "COPY imported FROM STDIN WITH (ENCODING 'SJIS')", '0A000')
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'COPY encoding observations matched PostgreSQL')


if __name__ == '__main__':
    main()
