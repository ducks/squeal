"""Compare simple COPY OUT frames and psql output with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import subprocess
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from storage import PSQL, Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:5])
            frames = [(e['tag'], e['body_hex']) for e in events if e['tag'] != 'E']
            errors = [tuple(e['fields'].get(k) for k in 'CMPH') for e in events if e['tag'] == 'E']
            results.append((sql, frames, errors))

        check('CREATE TABLE lines (id int, label text)')
        check('COPY public.lines TO STDOUT')
        check('COPY lines TO STDOUT WITH (HEADER true)')
        check(r"""INSERT INTO lines VALUES (1, 'a'),(2, 'b,c'),(3, '"d"'),(4, ''),
               (5, NULL),(6,E'x\ny\tz\r\b\f\013\\'), (7,'\.'), (8,'\N'),(9,'雪')""")
        check('COPY lines TO STDOUT')
        check('COPY lines (label, id) TO STDOUT')
        check('COPY lines (label, label) TO STDOUT', '42701')
        check('COPY lines (missing) TO STDOUT', '42703')
        check('COPY lines TO STDOUT CSV FORCE QUOTE missing', '42703')
        check('COPY lines TO STDOUT CSV FORCE QUOTE id,id', '42701')
        check('COPY (SELECT 1 AS x) TO STDOUT WITH (FORCE_QUOTE (x))', '0A000')
        check('COPY (SELECT 1/0) TO STDOUT', '22012')
        check('COPY (SELECT label FROM lines ORDER BY id) TO STDOUT CSV')
        check('COPY (SELECT label FROM lines WHERE id = 1) TO STDOUT CSV HEADER FORCE QUOTE label')
        check(r"COPY lines TO STDOUT CSV QUOTE '''' ESCAPE E'\\'")
        check("""COPY lines TO STDOUT WITH (FORMAT csv, QUOTE '!', ESCAPE '"', FORCE_QUOTE *)""")
        check("COPY lines TO STDOUT WITH (FORMAT csv, QUOTE ',')", '22023')
        check("COPY lines TO STDOUT WITH (FORMAT csv, QUOTE 'xx')", '0A000')
        check("COPY lines TO STDOUT WITH (FORMAT csv, ESCAPE '')", '0A000')
        check("COPY lines TO STDOUT WITH (ESCAPE '!')", '0A000')
        check('COPY lines TO STDOUT WITH (FORMAT csv, HEADER, FORCE_QUOTE (id,label))')
        check('COPY lines TO STDOUT WITH (FORMAT csv, HEADER false, FORCE_QUOTE *)')
        check('COPY (SELECT id, label FROM lines WHERE false) TO STDOUT WITH (FORMAT CSV, HEADER)')
        check('COPY (SELECT id, label FROM lines WHERE id=1 FOR UPDATE) TO STDOUT')
        check("COPY (SELECT 'café') TO STDOUT WITH (ENCODING 'LATIN1')")
        check("COPY (SELECT '雪') TO STDOUT WITH (ENCODING 'LATIN1')", '22P05')
        check("COPY (SELECT 'café') TO STDOUT WITH (FORMAT CSV, ENCODING 'LATIN1')")
        check('CREATE VIEW greetings AS SELECT label FROM lines')
        check('COPY greetings TO STDOUT', '42809')
        check('COPY (SELECT label FROM greetings) TO STDOUT')
        check('COPY (SELECT id INTO TEMP other FROM lines) TO STDOUT', '0A000')
        check('COPY (SELECT * FROM lines) FROM STDIN', '42601')
        check('COPY (SELECT * FROM lines) (id,label) TO STDOUT', '42601')
        check('COPY (SELECT 12 / (id - 3) FROM lines) TO STDOUT', '22012')
        check('BEGIN')
        check("INSERT INTO lines VALUES (10, 'last')")
        check('COPY lines TO STDOUT')
        check('COPY greetings TO STDOUT', '42809')
        check('ROLLBACK')
        check('COPY lines TO STDOUT')
        check('CREATE TABLE child () INHERITS (lines)')
        check("INSERT INTO child VALUES (11, 'child')")
        check('COPY lines TO STDOUT')
        check('COPY (SELECT * FROM lines) TO STDOUT')

    script = r"""
\copy lines to stdout
\copy (select id, 'id', 'id""'||label,(id + 1)*id,label from lines where id=3) to stdout
copy (select label from lines order by id) to stdout csv header force quote label;
"""
    output = subprocess.run([PSQL, '-X', '-q', '-v', 'ON_ERROR_STOP=1', '-h', '127.0.0.1',
                             '-p', str(port), '-U', 'tester', 'postgres'],
                            input=script.encode(), capture_output=True, check=True, timeout=15)
    results.append(('psql', output.stdout, output.stderr))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-copy-out-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'COPY OUT wire and psql comparisons matched PostgreSQL')
