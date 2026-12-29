"""Compare composite subtype access, dependencies and named bounds through restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events[:3])
            details = [(e['tag'], e['fields']['M']) for e in events if e['tag'] in ('N', 'E')]
            results.append((sql, code, rows(events), details,
                            [e['command'] for e in events if e['tag'] == 'C']))

        path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/rangetypes.sql'
        source = path.read_text()
        acl = source.split('-- CREATE TYPE AS RANGE checks for USAGE on subtype')[1].split('\n--')[0]
        rights = acl.strip().splitlines()
        assert len(rights) == 12
        if not restart:
            check("GRANT ALL ON SCHEMA public TO public")
            for i, sql in enumerate(rights):
                check(sql, '42501' if i == 4 else None)
            check("CREATE ROLE reader")
            check('CREATE TYPE coords AS (x int,y int,"Z" int)')
            check("REVOKE USAGE ON TYPE coords FROM PUBLIC")
            check("CREATE TYPE bounds AS RANGE (subtype=coords)")
            check("CREATE TABLE shapes(id int, r bounds)")
            check("""INSERT INTO shapes VALUES (1,bounds(row(1,2,3),row(4,5,6))),
                  (2,'["(4,1,0)","(4,1,)"]'),(3,'empty'),(4,NULL),
                  (5,bounds(NULL,row(-1,0,1)))""")
            check("SELECT bounds(row(1,NULL,1),row(1,2,3))", '22000')
            check("SELECT bounds(row(1,2,3), row(1,2,3))")
            check("SELECT bounds('(1,2,3)', '(1,2,4)')")
            check("SELECT row_to_json(row(4,'test',true,NULL))")
        check("SELECT id,r,lower(r),upper(r),row_to_json(upper(r)) FROM shapes ORDER BY r")
        check("SELECT id, (lower(r)).x, (upper(r)).\"Z\" FROM shapes ORDER BY id")
        oid = int(rows(query(client, "SELECT oid FROM pg_type WHERE typname='bounds'"))[0][0])
        text = b'["(1,2,)","(3,4,5)")'
        events = client.parse("SELECT $1", [oid]) + client.describe('S')
        events += client.bind([text], [0], [1]) + client.execute()
        assert not error_code(events), events
        assert next(e['columns'][0]['oid'] for e in events if e['tag'] == 'T') == oid
        binary = next(e['value_hex'][0] for e in events if e['tag'] == 'D')
        results.append(('binary', binary))
        client.sync()
        events = client.bind([bytes.fromhex(binary)], [1], [0]) + client.execute()
        assert not error_code(events), events
        results.append(('text', rows(events)))
        client.sync()
        check("SET ROLE reader")
        check("CREATE TYPE denied AS RANGE (subtype=coords)", "42501")
        check("RESET ROLE")
        if restart:
            check("DROP TABLE shapes")
            check("DROP TYPE coords", '2BP01')
            check("GRANT USAGE ON TYPE coords TO reader")
            check("SET ROLE reader")
            check("CREATE TYPE allowed AS RANGE (subtype=coords)")
            check("RESET ROLE")
            check("DROP TYPE allowed")
            check("DROP TYPE coords CASCADE")
            check("DROP ROLE reader")
            section = source.split('-- Ranges of composites')[1].split('-- Check behavior when subtype')[0]
            statements = '\n'.join(line for line in section.splitlines() if not line.startswith('--'))
            queries = [s.strip() for s in statements.split(';') if s.strip()]
            assert len(queries) == 5
            for i, sql in enumerate(queries):
                check(sql, '42P16' if i == 3 else None)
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
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'composite range observations matched PostgreSQL')
