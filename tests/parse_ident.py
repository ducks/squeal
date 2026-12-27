"""Compare qualified identifiers and bounded anonymous blocks with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    records = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            parameters = [e['parameter_oids'] for e in events if e['tag'] == 't']
            diagnostics = [tuple(e['fields'].get(k) for k in ('S', 'C', 'M', 'D'))
                           for e in events if e['tag'] in ('E', 'N')]
            tags = [e['command'] for e in events if e['tag'] == 'C']
            records.append((sql, [] if code else fields, parameters, rows(events), diagnostics, tags))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        for value in ['A.b', '_fOo3.bar$d', 'a.b.c.d.e', 'Ä_B.雪', ' "A""B" . "c .d " ',
                      '"""""x"', 'a.' + 'é' * 100]:
            check(f"SELECT parse_ident('{value}'), parse_ident('{value}')::name[]")
        for value in ['', ' ', '.', '.bad', 'a.  ', '3.xxx', 'a..b', '""', '"open', 'a.%', 'A.x[]']:
            check(f"SELECT parse_ident('{value}')", '22023')
        check("SELECT parse_ident('A.x[]', strict => false), parse_ident('abc()', false)")
        check("SELECT parse_ident(NULL), parse_ident('ok',NULL)")
        check(r"""SELECT parse_ident(E'X\rY')""", '22023')
        check(r"""SELECT E'\101\002\303\251', E'it\'s', E'abc\\d'""")
        check("""SELECT parts[1], parts[2], length(parts[2]), parts[3]
                 FROM parse_ident('A."' || repeat('x', 300) || '"') AS parts""")
        check("SELECT a[0],a[1],a[2] FROM (SELECT '[0:1]={a,b}'::text[] AS a) q")
        check("SELECT repeat('é', 3), repeat('x', -3), repeat(NULL, 3), NULL || 'text'")
        check("""SELECT format('%I.%I %s %%', 'select', 'A"B', 42), format('%s', NULL)""")
        check("SELECT format('%I', NULL)", '22004')
        check("SELECT 'format'::regproc", '42725')
        check("""DO $$ DECLARE names text[]; label text;
                 BEGIN names := parse_ident('AbC."Table X"');
                 label := format('%I.%I', names[1], names[2]);
                 RAISE NOTICE 'found %', label;
                 names := parse_ident('a.b');
                 RAISE NOTICE '% / % %%', names[2], names[3];
                 END $$""")
        check("SET client_min_messages TO warning")
        check("DO $$ BEGIN RAISE NOTICE 'hidden'; END; $$")
        check("RESET client_min_messages")
        check("DO $$ BEGIN RAISE NOTICE 'visible'; END; $$")
        stmt = 'SELECT parse_ident($1, $2), repeat($1, $3)'
        record('parse', client.named_parse(stmt, 'ident'))
        record('describe', client.named_describe('ident'))
        for values in [(b'X.y', b't', b'2'), (b'x[]', b'f', b'1'), (None, b't', b'5')]:
            record('bind', client.named_bind('ident', values=values))
            record('execute', client.named_execute())
            client.sync()
        if native:
            for sql, code in [
                ("DO $$ BEGIN PERFORM 1; END $$", '0A000'),
                ("SELECT repeat('x', 1048577)", '54000'),
                ("SELECT format('%L','x')", '0A000'),
            ]:
                assert error_code(query(client,sql)) == code, sql
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-ident-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port, native=True)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'identifier observations matched PostgreSQL')


if __name__ == '__main__':
    main()
