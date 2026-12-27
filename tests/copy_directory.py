"""Compare file COPY with PostgreSQL and exercise the server directory boundary."""
from contextlib import closing
import os
from pathlib import Path
import subprocess
import tempfile

from copy_cases import check_protocol, error_code, query
from search_path_reference import NamedClient, rows
from storage import NORMAL, Server
from transaction_timeout_reference import reference


def check(client, sql, code=None):
    events = query(client, sql)
    assert error_code(events) == code, (sql, events)
    assert not any(e['tag'] == 'G' for e in events)
    return (code, rows(events), [e['command'] for e in events if e['tag'] == 'C'],
            events[-1]['status'])


def observe(port, data):
    with closing(NamedClient(port)) as c:
        read = 'SELECT * FROM imported ORDER BY id'
        records = [check(c, 'CREATE TABLE imported (id int, label text DEFAULT \'empty\')')]
        records.append(check(c, 'ALTER TABLE imported ADD PRIMARY KEY (id)'))
        for filename, code in [('good', None), ('empty', None), ('missing', '58P01'),
                               ('short', '22P04'), ('badint', '22P02'), ('duplicate', '23505'),
                               ('badutf8', '22021')]:
            records.append(check(c, f"COPY imported FROM '{data}/{filename}'", code))
            records.append(check(c, read))
        for end in ('ROLLBACK', 'COMMIT'):
            records.append(check(c, 'BEGIN'))
            records.append(check(c, f"COPY imported (id) FROM '{data}/ids'"))
            records.append(check(c, read))
            records.append(check(c, end))
            records.append(check(c, read))
        records.append(check(c, 'BEGIN'))
        records.append(check(c, f"COPY imported FROM '{data}/missing'", '58P01'))
        records.append(check(c, read, '25P02'))
        records.append(check(c, 'ROLLBACK'))
        records.append(check(c, read))
        return records


def boundaries(db, data):
    with closing(NamedClient(db.port)) as c:
        check(c, 'CREATE TABLE probe (v int)')
        for path in ['ids', data, f'{data}/.', f'{data}//ids', f'{data}/./ids',
                     f'{data}/../outside', f'{data}/sub/ids', f'{data}/sub',
                     f'{data}/link', f'{data}/pipe', f'{data}2/ids']:
            check(c, f"COPY probe FROM '{path}'", '42501')
        check(c, "COPY probe FROM PROGRAM 'echo 1'", '0A000')
        check(c, f"COPY probe FROM '{data}/ids' WITH (FORMAT binary)", '0A000')
        check(c, 'BEGIN')
        check(c, f"COPY probe FROM '{data}/link'", '42501')
        check(c, 'SELECT * FROM probe', '25P02')
        check(c, 'ROLLBACK')
        for filename in ['large', 'many']:
            check(c, f"COPY probe FROM '{data}/{filename}'", '54000')
        assert not check(c, 'SELECT * FROM probe')[1]
        data.rename(data.with_name('original'))
        data.mkdir()
        (data / 'ids').write_text('99\n')
        check(c, f"COPY probe FROM '{data}/ids'")
        assert check(c, 'SELECT * FROM probe ORDER BY v')[1] == [['8'], ['9']]


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-copy-') as tmp:
        base = Path(tmp).resolve()
        data = base / 'input'
        (data / 'sub').mkdir(parents=True)
        (data / 'sub/ids').write_text('44\n')
        (base / 'outside').write_text('77\n')
        (data / 'link').symlink_to(base / 'outside')
        (base / 'linked').symlink_to(data)
        os.mkfifo(data / 'pipe')
        (data / 'good').write_text('1\ta\\tb\n2\t\\N\n3\t東京\n4\t\\\\N')
        (data / 'empty').touch()
        (data / 'short').write_text('5\tok\n6\n')
        (data / 'badint').write_text('5\tok\nbad\tbad\n')
        (data / 'duplicate').write_text('5\tok\n1\tdup\n')
        (data / 'badutf8').write_bytes(b'5\tok\n6\t\xff\n')
        (data / 'ids').write_text('8\n9\n')
        (data / 'many').write_text('7\n' * 10001)
        with (data / 'large').open('wb') as file:
            file.truncate(8 * 1024 * 1024 + 1)
        for source in ['relative', '/', base / 'linked', data / 'ids', f'{data}/../input']:
            failed = subprocess.run([NORMAL, '--listen', '127.0.0.1:0', '--copy-from-dir', source],
                                    capture_output=True, timeout=5)
            assert failed.returncode != 0 and b'--copy-from-dir' in failed.stderr, source
        pg = reference(base)
        db = Server(base / 'store', base, extra=['--copy-from-dir', data])
        try:
            expected = observe(pg.port, data)
            actual = observe(db.port, data)
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            check_protocol(pg.port, db.port)
            boundaries(db, data)
        finally:
            db.kill()
            pg.kill()
        db = Server(base / 'store', base)
        try:
            with closing(NamedClient(db.port)) as c:
                check(c, f"COPY probe FROM '{data}/ids'", '42501')
                assert check(c, 'SELECT * FROM imported ORDER BY id') == expected[-1]
        finally:
            db.kill()
        print(len(expected), 'file COPY observations matched, directory and restart checks passed')


if __name__ == '__main__':
    main()
