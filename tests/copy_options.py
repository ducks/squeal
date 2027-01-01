"""Exercise COPY filters, skipped input, DEFAULT markers and FREEZE errors."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from copy_directory import check
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port, data):
    observations = []
    with closing(NamedClient(port)) as c:
        def run(sql, code=None):
            observations.append(check(c, sql, code))

        def capture(sql, events, code):
            assert error_code(events) == code, (sql, events)
            observations.append((sql, [e['command'] for e in events if e['tag'] == 'C'],
                                 [(e['tag'], e['fields']['C'], e['fields']['M'])
                                  for e in events if e['tag'] in ('E', 'N')],
                                 events[-1]['status']))

        def load(sql, content, code=None):
            c.send('Q', (sql + '\0').encode())
            initial = c.read_until({'G', 'E'})
            assert initial[-1]['tag'] == 'G', (sql, initial)
            c.send('d', content)
            c.send('c')
            capture(sql, c.read_until({'Z'}), code)

        run("CREATE TABLE inventory(id int NOT NULL, label text DEFAULT 'planned', n int DEFAULT 12)")
        read = 'SELECT * FROM inventory ORDER BY id'
        load("COPY inventory FROM STDIN (DEFAULT 'D')", b'1\tD\tD\n2\t\\104\t3\n')
        load("COPY inventory FROM STDIN (FORMAT csv, DEFAULT 'D')", b'3,D,4\n4,"D",D\n')
        load("COPY inventory (label,id) FROM STDIN (DEFAULT '')", b'\t5\n')
        load("COPY inventory FROM STDIN (DEFAULT 'D')", b'D\ttext\t1\n', '22P04')
        run(read)
        load('COPY inventory FROM STDIN WHERE (n < 10)', b'6\ta\t11\n7\tb\t4\n8\tc\t\\N\n')
        load('COPY inventory (id, label) FROM STDIN WHERE n = 12', b'9\td\n')
        load("COPY inventory FROM STDIN (ON_ERROR ignore, DEFAULT 'X') WHERE id > 10",
             b'a\tb\tc\n10\ta\t4\n11\tX\t5\n12\tb\tbad\n')
        load("COPY inventory FROM STDIN (ON_ERROR ignore)", b'13\tz\t5\n14\tz\tbad\n')
        load("COPY inventory FROM STDIN (ON_ERROR ignore)", b'15\tz\t5\n16\ty\n', '22P04')
        run(read)
        load('COPY inventory FROM STDIN (ON_ERROR ignore)', b'17\tx\t5\n\\N\ty\t7\n', '23502')
        load('COPY inventory FROM STDIN (ON_ERROR ignore)', b'18\ty\t9999999999999999999\n')
        load('COPY inventory FROM STDIN (ON_ERROR stop) WHERE inventory.id > 10', b'19\tc\t10\n')
        run(read)
        run('BEGIN')
        run(f"COPY inventory FROM '{data}' WHERE n < 10")
        run(read)
        run('ROLLBACK')
        run(read)
        run("CREATE TEMP TABLE limited(x varchar(5) DEFAULT 'too long', y int)")
        load('COPY limited FROM STDIN', b'')
        run("COPY limited FROM STDIN (DEFAULT '')", '22001')
        run("COPY inventory FROM STDIN (FORMAT csv, DEFAULT '')", '0A000')
        run("COPY inventory FROM STDIN (FORMAT csv, DEFAULT ',')", '0A000')
        run("COPY inventory FROM STDIN (ON_ERROR bogus)", '22023')
        run('CREATE TABLE lists(k int) PARTITION BY LIST(k)')
        sql = "COPY lists FROM STDIN (FREEZE)"
        capture(sql, query(c, sql), '0A000')
        run("COPY inventory FROM STDIN (DEFAULT E'\\n')", '22023')
        run(r"COPY inventory FROM STDIN (DEFAULT '\N')", '0A000')
        run("CREATE TEMP TABLE prices(k int, p int DEFAULT 9)")
        load("COPY prices FROM STDIN (DEFAULT 'D', ON_ERROR ignore) WHERE p > 2",
             b'1\t2\n2\tD\n3\tbad\n')
        run('SELECT * FROM prices')
    return observations


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-copy-options-') as temp:
        base = Path(temp)
        source = base / 'data'
        source.mkdir()
        data = source / 'inventory'
        data.write_text('21\tnew\t7\n22\tretired\t12\n')
        pg = reference(base)
        try:
            expected = observe(pg.port, data)
        finally:
            pg.kill()
        db = Server(base / 'store', base, extra=['--copy-from-dir', source])
        try:
            actual = observe(db.port, data)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'COPY option observations matched PostgreSQL')
