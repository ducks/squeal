"""Compare path closure, metadata and persistence with PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    records = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            parameters = [e['parameter_oids'] for e in events if e['tag'] == 't']
            positions = [e['fields'].get('P') for e in events if e['tag'] == 'E']
            records.append((sql, fields, parameters, rows(events), code, positions))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        if not restart:
            for name in ('isopen', 'isclosed', 'popen', 'pclose'):
                check(f"SELECT {name}(NULL), pg_catalog.{name}('[1,2]'), '{name}'::regproc::oid")
                check(f"SELECT {name}('[]')", '22P02')
                check(f"SELECT {name}('1,2'::text)", '42883')
                check(f"SELECT {name}()", '42883')
            check('CREATE TABLE paths (id int, p path)')
            check("INSERT INTO paths VALUES (1, '[(0,1),(0,1)]'), (2,'((5,7))'), "
                  "(3, '1,2,3,4'), (4,'[(-0,Infinity),(NaN,1.25)]'), (5,NULL)")
            check("INSERT INTO paths VALUES (6,'[2,3]'), (7,'[(,2),(3,4)]')", '22P02')
            check("SELECT * FROM pg_input_error_info('[(1,2),(3)]', 'path')")
            check("SELECT id, p, popen(p), pclose(p), p FROM paths ORDER BY id")
            check("SELECT id FROM paths WHERE isopen(p) ORDER BY id")
            check("SELECT id FROM paths WHERE isclosed(p) ORDER BY id")
            check("UPDATE paths SET p=pclose(p) WHERE isopen(p)")
            check("UPDATE paths SET p=popen(p) WHERE id=2")
            stmt = 'SELECT isclosed($1), isopen($1), pclose($1), popen($1)'
            record('parse', client.named_parse(stmt, 'paths'))
            record('describe', client.named_describe('paths'))
            for value in (b'1,2', b'[(3,4)]', None):
                record('bind', client.named_bind('paths', values=(value,)))
                record('execute', client.named_execute())
                client.sync()
        check('SELECT id, p, isopen(p), isclosed(p), popen(pclose(p)), pclose(popen(p)) '
              'FROM paths ORDER BY id')
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-path-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        actual = []
        for restart in (False, True):
            db = Server(base / 'native', base)
            try:
                actual.extend(observe(db.port, restart))
            finally:
                db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'path observations matched PostgreSQL')


if __name__ == '__main__':
    main()
