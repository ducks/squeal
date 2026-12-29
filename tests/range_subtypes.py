"""Compare user range endpoints, sorted set differences and index recovery."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            results.append((sql, rows(events), [e['command'] for e in events if e['tag'] == 'C'], code))

        if not restart:
            path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/rangetypes.sql'
            source = path.read_text()
            check('CREATE TYPE textrange AS RANGE (subtype=text,collation="C")')
            text = source.split('-- Apply a subset of the above tests on a collatable type, too')[1].split('-- test canonical form')[0]
            for line in text.splitlines():
                if line and not line.startswith('--'):
                    check(line)
            check("""INSERT INTO textrange_test VALUES ('[Z,a)'),('[Ä,Ω]'),('[a''b,c)')""")
            arrays = source.split('-- Ranges of arrays')[1].split('-- Ranges of composites')[0]
            bits = source.split('-- Check behavior when subtype lacks a hash function')[1].split('-- OUT/INOUT')[0]
            probes = [line for line in (arrays + bits).splitlines() if line and not line.startswith('--')]
            assert len(probes) == 9
            for sql in probes:
                check(sql, '22000' if '-- fail' in sql else None)
            check('CREATE TYPE other AS RANGE (subtype=integer[])')
            check("CREATE TYPE bad AS RANGE (subtype=varbit,collation=\"C\")", '42809')
            check("CREATE TYPE bad AS RANGE (subtype=int4[],subtype_diff=bogus)", '42883')
            check("SELECT arrayrange(ARRAY[1],ARRAY[3])::other", '42846')
            check("SELECT arrayrange(ARRAY[1,NULL], ARRAY[1,2])", '22000')
            check("SELECT varbitrange(B'11', B'1')", '22000')
            check("SELECT '[0102,11]'::varbitrange", '22P02')
            check("SELECT varbitrange(B'0',B'10'),varbitrange('01','11','[]')")
            check("SELECT arrayrange(ARRAY[1,2],ARRAY[1,2],'[]'), arrayrange(ARRAY[1],ARRAY[1])")
            check("SELECT ARRAY[1,NULL] <@ arrayrange(ARRAY[1,2],ARRAY[2,1])")
            check("SELECT '10'::varbit <@ '(0,11)'::varbitrange")
            check("SELECT 'empty'::varbitrange EXCEPT SELECT 'empty'::varbitrange")
            check("SELECT 1,2 EXCEPT SELECT 1", "42601")
            check("SELECT 1 EXCEPT SELECT 'abc'::text", "42804")
            check("SELECT 3 UNION ALL SELECT 3 EXCEPT ALL SELECT 3 UNION ALL SELECT 4 ORDER BY 1")
            check("SELECT NULL::int UNION ALL SELECT NULL::int EXCEPT SELECT NULL::int")
            check("CREATE TABLE spans(id int,a arrayrange,b varbitrange)")
            check("CREATE INDEX ar_order ON spans (a pg_catalog.range_ops)")
            check("CREATE INDEX vb_order ON spans (b)")
            check("""INSERT INTO spans VALUES
                (1,'empty','empty'),(2,'(,)','(,)'),(3,NULL,NULL),
                (4,arrayrange(ARRAY[1,2],ARRAY[2,1]),'(01,10)'),
                (5,arrayrange(ARRAY[1,2],ARRAY[2,1]),'(01,10)'),
                (6,'["{1,2}","{1,NULL}"]','[0,1]'),
                (7,arrayrange(ARRAY[[1,2]],ARRAY[[4,5]]),'["",0)'),
                (8,arrayrange('[0:1]={1,2}','[1:2]={1,2}'),'[1,11)'),
                (9,'(,{2}]','(,01]'),(10,'[{1},)','[10,)')""")
            check("UPDATE spans SET b='(00,10]' WHERE id=6")
            check("INSERT INTO spans VALUES (11,'empty','(,1)')")
            check("DELETE FROM spans WHERE id=11")
        check("SELECT t.typname,r.rngsubtype,r.rngcollation FROM pg_type t JOIN pg_range r "
              "ON r.rngtypid=t.oid WHERE t.typname IN ('arrayrange','varbitrange') ORDER BY t.typname")
        check("SELECT id,lower(a),upper(a),lower(b),upper(b) FROM spans ORDER BY id")
        check("SELECT b FROM spans EXCEPT ALL SELECT b FROM spans WHERE id IN (3,4) ORDER BY b")
        check("SELECT a FROM spans EXCEPT DISTINCT SELECT a FROM spans WHERE id=4 ORDER BY a")
        check("SET enable_seqscan=off")
        check("SET enable_bitmapscan=off")
        check("SET enable_indexonlyscan=off")
        check("SELECT tr FROM textrange_test WHERE tr > 'empty' ORDER BY tr")
        check("EXPLAIN (COSTS OFF) SELECT tr FROM textrange_test WHERE tr >= '[a''b,c)' ORDER BY tr")
        for column, key in [('a', '["{1,2}","{2,1}")'), ('b', '(01,10)')]:
            check(f"SELECT {column} FROM spans ORDER BY {column}")
            check(f"SELECT {column} FROM spans ORDER BY {column} DESC")
            for op in ['=', '<', '>', '<=', '>=']:
                check(f"SELECT {column} FROM spans WHERE {column} {op} '{key}' ORDER BY {column}")
            check(f"EXPLAIN (COSTS OFF) SELECT id FROM spans WHERE {column} > 'empty' ORDER BY {column}")
        for name, text in [('arrayrange', b'["{1,NULL}","{2,3}")'), ('varbitrange', b'[01,111)')]:
            oid = int(rows(query(client, f"SELECT oid FROM pg_type WHERE typname='{name}'"))[0][0])
            events = client.parse("SELECT $1", [oid]) + client.describe('S')
            events += client.bind([text], [0], [1]) + client.execute()
            assert not error_code(events), events
            assert next(e['columns'][0]['oid'] for e in events if e['tag'] == 'T') == oid
            binary = next(e['value_hex'][0] for e in events if e['tag'] == 'D')
            results.append((name, binary))
            client.sync()
            events = client.bind([bytes.fromhex(binary)], [1], [0]) + client.execute()
            assert not error_code(events), events
            results.append((name, rows(events)))
            client.sync()
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                    with closing(Client(server.port)) as client:
                        sql = "SELECT varbitrange(repeat('0',35000)::varbit,repeat('1',35000)::varbit)"
                        assert error_code(query(client, sql)) == '54000'
                        assert error_code(query(client, 'CREATE TYPE bad AS RANGE(subtype=bool[])')) == '0A000'
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'range subtype observations matched PostgreSQL')
