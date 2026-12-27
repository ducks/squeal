"""Probe C-locale lower against PostgreSQL 18.7."""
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

        check("SELECT lower('AZÉ雪'), pg_catalog.lower('Aa'::varchar), lower(NULL::text)")
        check("CREATE TABLE themes (id int, name varchar, user_selectable boolean)")
        check("INSERT INTO themes VALUES (-1,'Zulu',false),(2,'beta',true),(3,'CHARLIE',true),"
              "(4,'alpha',false),(5,NULL,true)")
        check('SELECT id,name FROM themes WHERE (id = -1 OR user_selectable) ORDER BY lower(name)')
        check('SELECT lower(name) AS key FROM themes ORDER BY key')
        check("SELECT lower(name) FROM themes WHERE lower(name) = 'charlie'")
        check('SELECT lower(1)', '42883')
        for name, sql, values in [
            ('fold', 'SELECT lower($1)', (b'MiXeD',)),
            ('null_value', 'SELECT lower($1::varchar)', (None,)),
        ]:
            record('parse', client.named_parse(sql, name))
            record('describe', client.named_describe(name))
            record('bind', client.named_bind(name, values=values))
            record('execute', client.named_execute())
            client.sync()
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-lower-') as temp:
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
        print(len(expected), 'lower observations matched PostgreSQL')


if __name__ == '__main__':
    main()
