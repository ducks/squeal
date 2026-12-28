"""Compare SQL row constructor comparisons against PostgreSQL."""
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
            if code:
                f = next(e["fields"] for e in events if e["tag"] == "E")
                results.append((sql, code, f["M"],f.get("P")))
                return
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events)))

        check("SELECT ROW(1)=ROW(1), (1,2), (1), ROW(2,3)::text")
        for left, right in [
            ('1,1', '1,1'), ('1,NULL','1,2'), ('NULL,1','NULL,1'),
            ('NULL,1','NULL,2'), ('1,NULL','2,NULL'), ('1,4,NULL','1,2,9'),
            ('1,2,3', '1,2,4'), ("'abc'::name,12::oid", "'abc',1_000_000"),
            ("'abs'::name,0::oid", "'abs',0"),
            ("'abs'::name,'20'::oidvector", "'abs',NULL"),
            ("'abz'::name,'20'::oidvector", "'abs',NULL"),
            ("'abc'::name,'20'::oidvector", "'abc','100'"),
            ("1::smallint,'a'::text", "1::bigint,'b'::varchar"),
            ("'x'::char(4), 1", "'x'::char(2), 2"),
        ]:
            for op in ['=', '<>', '!=', '<', '<=', '>', '>=',
                       'IS DISTINCT FROM', 'IS NOT DISTINCT FROM']:
                check(f"SELECT ({left}) {op} ROW({right}), ROW({right}) {op} ({left})")
        check("SELECT ROW() IS NOT DISTINCT FROM ROW(), ROW() IS DISTINCT FROM ROW()")
        check("SELECT ROW()=ROW()", '0A000')
        check("SELECT ROW(1,2)=ROW(1)", '42601')
        check("SELECT ROW(1) IS DISTINCT FROM ROW(1,2)", '42601')
        check("SELECT ROW(1) = 1", '42883')
        check("SELECT 1_000_000, 12_345.6_7, 2.0e1_0")
        check("SELECT 1__0", '42601')
        check("CREATE TABLE sample (n int, a name, b oid, args oidvector)")
        check("INSERT INTO sample VALUES (1,'abs',11,'20'), (2,'abs',11,'1700'), "
              "(3,'abs',0,'1 1'), (4,'abs',NULL,''), (5,'abc',12,NULL), (6,NULL,1,'4')")
        check("SELECT n FROM sample WHERE (a,b) > ('abs',0) ORDER BY a,args,b LIMIT 1")
        check("SELECT n FROM sample WHERE (a,b) < ('abs',1_000_000) "
              "ORDER BY a DESC,args DESC,b DESC LIMIT 1")
        check("SELECT n,args FROM sample ORDER BY args")
        check("SELECT '20'::oidvector AS v UNION ALL SELECT '100'::oidvector "
              "UNION ALL SELECT '1 1'::oidvector ORDER BY v")
        check("SELECT n FROM sample WHERE args IN ('20','1 1') ORDER BY n")
        check("SELECT '100'::oidvector < '1 1'::oidvector, '100'::oidvector > '20'::oidvector")
        check("SELECT n,(a,args)>=('abs',NULL),(a,b)=(NULL,11) FROM sample ORDER BY n")
        check("SELECT n FROM sample WHERE (a,args)<('abs',NULL) AND a>='abs' ORDER BY n")
        check("SELECT (n, 1/(n-1)) > (0,1) FROM sample ORDER BY n")
        check("SELECT (n, 1/(n-1)) = (0,1) FROM sample ORDER BY n")
        check("SELECT (n, 1/(n-1)) > (1,1) FROM sample", '22012')
        check("SELECT proname, proargtypes, pronamespace FROM pg_proc "
              "WHERE (proname, proargtypes) >= ('abs', NULL) AND proname <= 'abs' "
              "ORDER BY proname, proargtypes, pronamespace")
        sql = "SELECT (a,b) >= ($1,$2) AS matches FROM sample ORDER BY n"
        for fmt in [0, 1]:
            events = client.parse(sql) + client.describe('S')
            assert not error_code(events), events
            results.append(('describe', fmt, frames(events)))
            for values in [[b'abc', b'0'],[b'abs',b'11'], [b'abs',None]]:
                events = client.bind(values, [], [fmt]) + client.describe('P') + client.execute()
                assert not error_code(events), events
                results.append((sql, fmt, frames(events)))
                client.sync()
        if native:
            for sql in ["SELECT ROW(ROW(1))=ROW(ROW(1))", "SELECT DISTINCT (n,a) FROM sample"]:
                assert error_code(query(client, sql)) == '0A000', sql
            wide = ','.join('1' for _ in range(129))
            assert error_code(query(client, f"SELECT ({wide})=({wide})")) == '54000'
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
        print(len(expected), 'row comparison observations matched PostgreSQL')
