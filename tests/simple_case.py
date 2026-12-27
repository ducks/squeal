"""Compare simple CASE values, result types, lazy evaluation and restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


PRIORITY = 'CASE categories.search_priority WHEN 5 THEN 3 WHEN 2 THEN 1 ELSE 2 END'


def observe(port, restart=False):
    results = []
    with closing(Client(port)) as client:
        def record(label, events, code=None):
            assert error_code(events) == code, (label, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            results.append((label, fields if not code else [], params, rows(events), code))
            return rows(events)

        def check(sql, code=None):
            return record(sql, query(client, sql), code)

        if not restart:
            check("SELECT CASE 1 WHEN 1 THEN 2 END")
            check("SELECT CASE 'a' WHEN 'b' THEN 'no' WHEN 'a' THEN 'yes' END")
            check("SELECT CASE NULL WHEN NULL THEN 1 END, CASE NULL::int WHEN NULL THEN 1 ELSE 2 END")
            check("SELECT CASE true WHEN NULL THEN 'bad' WHEN true THEN 'ok' WHEN true THEN 'later' END")
            check("SELECT CASE 2::smallint WHEN 2147483648 THEN 3 WHEN '2' THEN 4::bigint END")
            check("SELECT CASE 3 WHEN 2::numeric THEN 5 WHEN 3::float8 THEN 7 ELSE 9 END")
            check("SELECT CASE CASE 1 WHEN 1 THEN 2 END WHEN 2 THEN CASE WHEN true THEN 3 END END")
            check("SELECT CASE 1 ELSE 2 END", '42601')
            check("SELECT CASE '1' WHEN 1 THEN 2 END", '42883')
            check("SELECT CASE 1 WHEN 1 THEN 2 WHEN false THEN 3 END", '42883')
            check("SELECT CASE 1 WHEN 1 THEN true ELSE 2 END LIMIT 0", '42804')
            check("SELECT CASE missing WHEN 'x' THEN 1 END LIMIT 0", '42703')
            check("SELECT CASE 1 WHEN 1 THEN 2 ELSE missing END", '42703')
            check("SELECT CASE 1 WHEN 'invalid' THEN 1 END", '22P02')
            check("CREATE TABLE categories (id int, search_priority smallint, raw text)")
            check("INSERT INTO categories VALUES (1,NULL,'4'),(2,5,'bad'),(3,0,'3'),(4,2,'2'),(5,5,'bad')")
            assert check(f"SELECT id FROM categories ORDER BY {PRIORITY} DESC, id") == [
                ['2'], ['5'], ['1'], ['3'], ['4']]
            check(f"SELECT DISTINCT {PRIORITY} AS weight FROM categories ORDER BY weight")
            check("SELECT id, CASE search_priority WHEN 5 THEN 1 WHEN raw::int THEN 2 ELSE raw::int END "
                  "FROM categories ORDER BY id")
            check("SELECT id FROM categories WHERE CASE search_priority WHEN 5 THEN true ELSE false END ORDER BY id")
            check("SELECT id FROM categories LIMIT CASE search_priority WHEN 1 THEN 1 END", '42P10')
            check("SELECT id FROM categories LIMIT CASE 1 WHEN 1 THEN 1 END")
            check(f"CREATE VIEW weighted AS SELECT id, {PRIORITY} AS weight FROM categories")
            # A repeated test could switch from false to true between the two WHEN clauses.
            observed = check("SELECT CASE (random() < '0.5'::float8) WHEN true THEN 1 WHEN false THEN 1 END "
                             "FROM categories a, categories b, categories c")
            assert observed == [['1']] * 125
            for sql, binds in [
                ("SELECT CASE $1 WHEN 'basil' THEN $2 ELSE 42 END", [(b'basil', b'3'), (b'other', b'7')]),
                ("SELECT CASE $1::smallint WHEN $2 THEN 'yes' ELSE 'no' END", [(b'5', b'5'), (None, None)]),
            ]:
                record(sql, client.parse(sql) + client.describe('S'))
                for values in binds:
                    record(values, client.bind(values) + client.execute() + client.sync())
        check("SELECT id,weight FROM weighted ORDER BY weight DESC,id")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-simple-case-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in (False, True):
            db = Server(base / 'native', base)
            try:
                actual.extend(observe(db.port, restart))
            finally:
                db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'simple CASE observations matched PostgreSQL')


if __name__ == '__main__':
    main()
