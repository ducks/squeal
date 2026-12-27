"""Probe uncorrelated SELECT sources against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def nested(n):
    sql = "SELECT 1 AS id"
    for _ in range(n):
        sql = f"SELECT d.id FROM ({sql}) AS d"
    return sql


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            messages = [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '42P10']
            results.append((sql, fields, rows(events), code, messages))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check('SELECT "groups"."id" FROM (SELECT 0 AS id) AS groups')
        check('SELECT * FROM (SELECT 1)')
        check("SELECT label FROM (SELECT 'thing' AS label)")
        check("SELECT q.* FROM (SELECT NULL AS empty, 2 AS num) q")
        check('SELECT x FROM (SELECT 1 AS x), (SELECT 2 AS y)')
        check('SELECT d.v FROM (SELECT 1 AS v, 2 AS v) d', '42702')
        check('SELECT id FROM (SELECT 1 AS id) d, (SELECT 2 AS id) e', '42702')
        check('SELECT d.id FROM (SELECT 1 AS id) d, (SELECT 2 AS id) d', '42712')
        check('SELECT d.id FROM (SELECT 1 AS other) d', '42703')
        check('SELECT private_source.id FROM (SELECT 1 AS id) d', '42P01')
        check('SELECT * FROM (SELECT n FROM missing) d', '42P01')
        check('CREATE TABLE items (id integer, alt integer)')
        check('INSERT INTO items VALUES (2, 3),(2, 1),(1, 2),(3, NULL)')
        check('CREATE VIEW filtered AS SELECT id,alt FROM items WHERE alt>1')
        check('SELECT q.id FROM (SELECT id FROM items WHERE false) q')
        check('SELECT q.id FROM (SELECT id FROM items ORDER BY id DESC LIMIT 2) q ORDER BY 1')
        check('SELECT q.id FROM (SELECT DISTINCT id FROM items) q ORDER BY 1')
        check('SELECT q.id,q.total FROM (SELECT id,sum(alt) AS total FROM items GROUP BY id) q ORDER BY 1')
        check('SELECT q.id FROM (SELECT id FROM items UNION SELECT alt FROM filtered) q ORDER BY 1')
        check('SELECT q.id FROM (SELECT * FROM filtered) q ORDER BY 1')
        check('SELECT q.id FROM (SELECT id FROM items) q JOIN items i ON q.id=i.alt ORDER BY 1')
        check('SELECT i.id,q.alt FROM filtered i LEFT JOIN (SELECT id,alt FROM items WHERE id=2) q '
              'ON q.id=i.id ORDER BY 1,2')
        check('SELECT i.id,q.alt FROM items i LEFT JOIN (SELECT id,alt FROM items WHERE id=2) q '
              'ON q.id=i.id ORDER BY 1,2')
        check("SELECT q.rel FROM (SELECT 'items'::regclass AS rel) q")
        check("SELECT id FROM (SELECT id FROM (SELECT id FROM items) i WHERE id<3) q ORDER BY id")
        check('SELECT x FROM (SELECT 1) d(x)')
        check('SELECT q.x,q.alt FROM items AS q(x) ORDER BY x,alt')
        check('SELECT q.* FROM (TABLE items) q(x,y) ORDER BY x,y')
        check('SELECT * FROM (SELECT * FROM items) q(x,y) ORDER BY x,y')
        check('SELECT * FROM items q(x,y,z)', '42P10')
        check('SELECT * FROM (TABLE items) q(x,y,z)', '42P10')
        check('SELECT * FROM (VALUES (1)) q(x,y)', '42P10')
        check('SELECT x FROM (VALUES (-1),(+2)) q(x)')
        for ty in ['float8', 'numeric']:
            values = ','.join(f'({n}::{ty})' for n in [-2.5,-1.5,-0.5,0.0,0.5,1.5,2.5])
            check(f'SELECT x, x::int2 AS int2_value FROM (VALUES {values}) t(x)')
        check(nested(6))
        for name, sql, values in [
            ('lookup', 'SELECT q.id FROM (SELECT id FROM items WHERE alt > $2) q WHERE q.id > $1 ORDER BY 1',
             (b'0', b'1')),
            ('constant', 'SELECT q.id FROM (SELECT $1::int AS id) q', (b'9',)),
            ('view', 'SELECT q.id FROM (SELECT id FROM filtered WHERE alt = $1) q', (b'2',)),
            ('sets', 'SELECT q.id FROM (SELECT id FROM items WHERE id=$1 UNION SELECT alt FROM items '
             'WHERE id=$2 ORDER BY 1 LIMIT $3) q ORDER BY 1', (b'3', b'2', b'2')),
        ]:
            record('parse', client.named_parse(sql, name))
            record('describe', client.named_describe(name))
            record('bind', client.named_bind(name, values=values))
            record('execute', client.named_execute())
            client.sync()
        if native:
            for sql, code in [
                (nested(7), '54000'),
                ('SELECT * FROM ' + ','.join(f'(SELECT 1) d{i}' for i in range(17)), '54000'),
                ('CREATE VIEW block AS SELECT d.v FROM (SELECT 1 AS v) d', '0A000'),
                ('SELECT * FROM items t,(SELECT t.id) q', '42P01'),
            ]:
                events = query(client, sql)
                assert error_code(events) == code, (sql, events)
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-derived-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'derived table observations matched PostgreSQL')


if __name__ == '__main__':
    main()
