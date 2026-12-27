"""Probe NULL-safe comparisons against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        for operator in ('IS DISTINCT FROM', 'IS NOT DISTINCT FROM'):
            for left, right in [('NULL', 'NULL'), ('NULL::int', 'NULL::int'),
                                ('1', 'NULL::bigint'), ('NULL::int', '2'),
                                ('1', '1::bigint'), ('1', '2'), ("'a'", "'b'"),
                                ('TRUE', 'FALSE'), ('NULL', "'{}'::json"),
                                ('1::numeric', '1.000::numeric')]:
                check(f'SELECT {left} {operator} {right}')
        check('CREATE TABLE categories(id integer, topic_id integer)')
        check('CREATE TABLE topics(id integer, category_id integer)')
        check('INSERT INTO categories VALUES (1,NULL),(2,2),(4,4)')
        check('INSERT INTO topics VALUES (1,1),(2,2),(3,2),(4,4),(5,NULL)')
        check('SELECT topics.id FROM topics LEFT OUTER JOIN categories ON categories.id=topics.category_id '
              'WHERE (categories.topic_id IS DISTINCT FROM topics.id OR topics.category_id = 4) '
              'ORDER BY topics.id')
        check('SELECT a.id,b.id FROM topics a JOIN topics b ON a.category_id IS NOT DISTINCT FROM b.category_id '
              'ORDER BY 1,2')
        check('SELECT 1 IS DISTINCT FROM true', '42883')
        check('SELECT NULL::json IS DISTINCT FROM NULL::json', '42883')
        for name, sql, values in [
            ('compare', 'SELECT id FROM topics WHERE category_id IS DISTINCT FROM $1 ORDER BY id', (b'2',)),
            ('equal', 'SELECT id FROM topics WHERE category_id IS NOT DISTINCT FROM $1 ORDER BY id', (None,)),
        ]:
            record('parse', client.named_parse(sql, name))
            record('describe', client.named_describe(name))
            record('bind', client.named_bind(name, values=values))
            record('execute', client.named_execute())
            client.sync()
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-distinct-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'distinctness observations matched PostgreSQL')


if __name__ == '__main__':
    main()
