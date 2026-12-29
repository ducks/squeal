"""Check name lists resolved through the catalog before OID membership."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from regclass_cases import check_protocol, decoded_rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, expected=None):
            events = query(client, sql)
            assert error_code(events) == expected, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T'
                      for c in e['columns']]
            error = next(((e['fields']['M'], e['fields'].get('P'))
                          for e in events if e['tag'] == 'E'), None)
            results.append((sql, fields, decoded_rows(events), error))

        check('CREATE TABLE rc_a(i int)')
        check('CREATE TABLE rc_b(i int)')
        check("SELECT relname FROM pg_class WHERE oid::regclass IN ('rc_a','rc_b') ORDER BY 1")
        check("SELECT 'rc_a'::regclass IN ('rc_b','public.rc_a'), "
              "'rc_b'::regclass NOT IN ('rc_a',NULL)")
        check("SELECT 1247::regclass IN ('pg_type','pg_class'), NULL::regclass IN ('rc_a','rc_b')")
        check("SELECT 'rc_a'::regclass IN ('rc_a','rc_missing')", '42P01')
        check("SELECT 1247::regclass IN ('pg_class','1247','pg_type')")
        check('DROP TABLE rc_a')
        check('DROP TABLE rc_b')
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            db = Server(root / 'db', root)
            try:
                for a, b in zip(observe(pg.port), observe(db.port), strict=True):
                    assert a == b, (a, b)
                print('9 regclass membership checks matched PostgreSQL')
                check_protocol(pg.port, db.port)
            finally:
                db.kill()
        finally:
            pg.kill()
