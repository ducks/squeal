"""Compare anonymous row descriptors, escaping and wire values against PostgreSQL."""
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
            results.append((sql, fields, rows(events)))

        check("SELECT ROW(), ROW(1), ROW(2,'anonymous'), ROW(3,'field')::text")
        check("SELECT ROW(NULL),ROW(''),ROW('',NULL,'',NULL),ROW(NULL::int,NULL::text)")
        check(r"""SELECT ROW('a,b','(x)','a"b','a\b','雪',' x ','{}','NULL')""")
        check("SELECT ROW('a\nb','a\tb','a\rb','é雪',true,false,-1,100.00)")
        check("""SELECT ROW(ROW(1,'x'), ROW(NULL,''), ROW(ROW('""'),2))""")
        check("SELECT ROW('2025-02-01'::date,'2025-02-01 12:35:00'::timestamp,"
              "'{1,2}'::int[], '[2,5)'::int4range, 'boo'::char(5))")
        check("SELECT ROW('42'::smallint,12::bigint,'a'::varchar(4),1.25::float8,'abc'::bytea)")
        for values in ['', '1,NULL', 'NULL,NULL', '1,2', "ROW(NULL),NULL"]:
            check(f"SELECT ROW({values}) IS NULL, ROW({values}) IS NOT NULL")
        check("CREATE TABLE records (i int, s text, b bool)")
        check("INSERT INTO records VALUES (1,'a',true),(2,'a,b',NULL),(3,NULL,false)")
        check("SELECT ROW(i,s,b) AS r,ROW(i+1,ROW(s,b)) FROM records ORDER BY i")
        check("SELECT ROW(1,2)::text || ROW(3,4)::text")
        check("SELECT ROW(2147483647 + i) FROM records", '22003')
        for sql, values in [
            ("SELECT ROW(),ROW(2,'literal',NULL,NULL::text,true)", []),
            ("SELECT ROW($1::integer,ROW($2::text, $3::bigint))", [b'4',b'x,y',None]),
            ("SELECT ROW(i,s,b) FROM records ORDER BY i", []),
            ("SELECT ROW('2020-01-01'::date,'x'::text,5.25::numeric,'{1,2}'::int[])", []),
        ]:
            for fmt in [0, 1]:
                events = client.parse(sql) + client.describe('S')
                events += client.bind(values, [], [fmt]) + client.describe('P') + client.execute()
                assert not error_code(events), (sql, events)
                results.append((sql, fmt, frames(events)))
                client.sync()
        assert error_code(client.parse("SELECT ROW($1)")) == '42P18'
        client.sync()
        if native:
            for depth in [1, 16]:
                sql = 'SELECT ' + 'ROW(' * depth + '1' + ')' * depth
                assert not error_code(query(client, sql))
            check_limit = [
                "SELECT ROW(" + ','.join('1' for _ in range(129)) + ')',
                'SELECT ' + 'ROW(' * 17 + '1' + ')' * 17,
                "SELECT ROW(repeat('x',3000000))",
            ]
            for sql in check_limit:
                events = query(client, sql)
                assert error_code(events) == '54000', (sql[:120], events[:1])
            assert not error_code(query(client, 'SELECT 1'))
            for sql in ["SELECT ROW(1) = ROW(1)", "SELECT DISTINCT ROW(i) FROM records"]:
                assert error_code(query(client, sql)) == '0A000', sql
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
        print(len(expected), 'anonymous record observations matched PostgreSQL')
