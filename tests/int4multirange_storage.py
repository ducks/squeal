"""Exercise integer multiranges under sequential, GiST and bitmap scans."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    scans = {}
    with closing(NamedClient(port)) as client:
        def read(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            commands = [e['command'] for e in events if e['tag'] == 'C']
            return sql, fields, commands, rows(events), code

        def check(sql, code=None):
            results.append(read(sql, code))

        if not restart:
            path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/multirangetypes.sql'
            block = path.read_text().split('-- test GiST index')[1].split('-- range_agg function')[0]
            statements = [s for s in block.splitlines() if s.endswith(';')]
            assert len(statements) == 90
            for sql in statements:
                check(sql)
            check("CREATE TABLE slots (id integer, m int4multirange DEFAULT '{}')")
            check("CREATE INDEX slots_index ON slots USING gist(m)")
            check("INSERT INTO slots(id) VALUES (0)")
            check("INSERT INTO slots VALUES (1,NULL),(2,'{(,)}'),(3,'{(,1),[4,)}'),"
                  "(4,'{[-2147483648,0)}'),(5,'{[2147483647,)}'),(6,'{[1,10)}'),"
                  "(7,'{[1,2),[9,10)}'),(8,'{[10,11)}'),(9,'{[2,3)}'),"
                  "(10,'{[8,10),[1,2),[2,8),empty}')")
            check("INSERT INTO slots VALUES (11,'{[1,2147483647]}')", "22003")
            check("CREATE TABLE combined AS SELECT range_agg(int4range(id,id+1)) AS m FROM slots")
            check("BEGIN")
            check("UPDATE slots SET m='{[2,4]}' WHERE id=2")
            check("SELECT id,m FROM slots WHERE m @> 6 ORDER BY id")
            check("ROLLBACK")
            check("UPDATE slots SET m='{[10,15),[1,3)}' WHERE id=8")
            check("DELETE FROM slots WHERE id=9")
            check("REINDEX INDEX slots_index")
        check("SELECT m FROM combined")
        check("SELECT int4multirange('{[1,2),[2,4)}'),int4multirange('{}'::text)")
        check("SELECT int4multirange('[1,3)')", '22P02')
        check("SELECT id FROM slots WHERE m @> '{[1,2)}' ORDER BY id")
        check("SELECT id FROM slots WHERE '{[1,2)}' <@ m ORDER BY id")
        check("SELECT m FROM slots ORDER BY m")
        check("SELECT id,m::text,lower(m),upper(m),isempty(m) FROM slots ORDER BY id")
        check("SELECT indclass,indkey FROM pg_index WHERE indexrelid='slots_index'::regclass")
        check("SET enable_seqscan=off")
        check("SET enable_indexscan=on")
        check("SET enable_bitmapscan=off")
        check("SET enable_indexonlyscan=off")
        check("EXPLAIN (COSTS OFF) SELECT id FROM slots WHERE m && '{[3,6)}'::int4multirange")
        # Compare every access path with the same full-scan reference.
        for mode in ('seqscan', 'indexscan', 'bitmapscan'):
            for option in ('seqscan', 'indexscan', 'bitmapscan'):
                check(f"SET enable_{option}=" + ('on' if option == mode else 'off'))
            scans[mode] = []
            for val in ["'empty'::int4range", "'{(,)}'::int4multirange",
                        "'{(,1),[4,)}'::int4multirange", "int4range(3,6)", "'{[1,2),[9,10)}'::int4multirange"]:
                for op in ['@>', '<@', '&&', '<<', '>>', '&<', '&>', '-|-']:
                    scans[mode].append(read(f'SELECT id FROM slots WHERE m {op} {val} ORDER BY id'))
            for test in ['@> 5', '@> 2147483647', '@> NULL::int', '= NULL::int4multirange',
                         "= '{[1,10)}'", "= '{[1,2),[9,10)}'", "&& NULL::int4range"]:
                scans[mode].append(read(f'SELECT id FROM slots WHERE m {test} ORDER BY id'))
        check("SELECT id FROM slots WHERE 5 <@ m ORDER BY id")
        for fmt in (0, 1):
            sql = "SELECT $1"
            results.append((sql, _conversation(client, sql, 4451, b'{[10,11),[2,3]}', 0, fmt)))
    return results, scans


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = [observe(pg.port, restart) for restart in (False, True)]
            for mode in ('indexscan', 'bitmapscan'):
                differences = [(a[0], a[3], b[3]) for a, b in zip(
                    expected[0][1]['seqscan'], expected[0][1][mode], strict=True) if a != b]
                print('PostgreSQL full scan vs', mode, 'differences', differences)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            checked = 0
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual, scans = observe(server.port, restart)
                    baseline, pg_scans = expected[int(restart)]
                    for a, b in zip(baseline, actual, strict=True):
                        assert a == b, (a, b)
                        checked += 1
                    for mode, checks in scans.items():
                        for a, b in zip(pg_scans['seqscan'], checks, strict=True):
                            assert a == b, (mode, a, b)
                            checked += 1
                finally:
                    server.kill()
            print(layout, checked, 'integer multirange observations matched PostgreSQL with full-scan reference for extra probes')
