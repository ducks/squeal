"""Compare anonymous row field projections against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql[:160], events[:2])
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            errors = [(e['fields']['M'], e['fields'].get('P'))
                      for e in events if e['tag'] == 'E']
            results.append((sql, fields, rows(events), errors))

        check("SELECT (ROW(1,'x')).f1, (ROW(1,'x'::text)).F2, (ROW(42)).f1::text")
        check("SELECT (ROW(NULL::varchar(7))).f1, (ROW(false,NULL::bigint)).f2")
        check("SELECT (ROW(NULL::int)).f1 IS NULL, (ROW(10)).f1 + 7 AS result")
        check("SELECT (ROW(ROW(3,'a,b'),1)).f1, (ROW((ROW(1,2)).f2,3)).f1")
        check("SELECT (ROW(1,2,3,4,5,6,7,8,9,10)).f10")
        check("CREATE TABLE records (i int, s text, b bool)")
        check("INSERT INTO records VALUES (1,'a',true),(2,'a,b',NULL),(3,NULL,false)")
        check("SELECT (ROW(i,s,b)).f2, (ROW(i,s,b)).f3 FROM records "
              "WHERE (ROW(i,s)).f1 > 1 ORDER BY i")
        for name in ['f0', 'f01', 'f2', 'other', '"F1"', '"f+1"']:
            check(f"SELECT (ROW(1)).{name}", '42703')
        check("SELECT (ROW()).f1", '42703')
        check("SELECT (ROW(ROW(1,2))).f1.f2", '42703')
        check("SELECT ((ROW(ROW(1,2))).f1).f2", '42703')
        check("SELECT (ROW(1)).f1.f2", '42809')
        check("SELECT (1).f1", '42809')
        check("SELECT (NULL).f1", '42809')
        check("SELECT ROW(1).f1", '42601')
        check("SELECT (ROW('x')).f1", 'XX000')
        check("SELECT (ROW(NULL)).f1", 'XX000')
        check("SELECT (ROW('x')).f1::int", 'XX000')
        for sql, values in [
            ("SELECT (ROW($1::int,$2::text)).f2, (ROW($3::bigint)).f1", [b'4', b'x,y', None]),
            ("SELECT (ROW(i,s,b)).f1, (ROW(ROW(s,b))).f1 FROM records ORDER BY i", []),
        ]:
            for fmt in [0, 1]:
                events = client.parse(sql) + client.describe('S')
                events += client.bind(values, [], [fmt]) + client.describe('P') + client.execute()
                assert not error_code(events), (sql, events)
                results.append((sql, fmt, frames(events)))
                client.sync()
        if native:
            events = query(client, 'SELECT (ROW(1))' + '.f1' * 65)
            assert error_code(events) == '54000', events[:2]
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port, True)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'row field observations matched PostgreSQL')
