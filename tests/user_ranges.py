"""Compare user-defined ranges, metadata and wire values with PostgreSQL."""
import tempfile
from contextlib import closing
from pathlib import Path

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False, native=False):
    results = []
    identities = {}
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, rows(events), [e['command'] for e in events if e['tag'] == 'C']))

        if not restart:
            check('BEGIN')
            check('CREATE TYPE transient AS RANGE (subtype=float8)')
            check("SELECT '[0,1)'::transient")
            aborted_oid = rows(query(client, "SELECT oid FROM pg_type WHERE typname='transient'"))[0][0]
            check('ROLLBACK')
            check("SELECT '[0,1)'::transient", '42704')
            check('CREATE TYPE float8range AS RANGE (subtype = float8, subtype_diff = float8mi)')
            check('CREATE TYPE textrange AS RANGE (subtype = text, collation = "C")')
            check('CREATE TYPE public.other AS RANGE (subtype = pg_catalog.float8)')
            check('CREATE TYPE other AS ENUM ()', '42710')
            check('CREATE TYPE other AS RANGE (subtype=float8)', '42710')
            check('CREATE TYPE bad AS RANGE (subtype=float8, subtype=float8)', '42601')
            check('CREATE TYPE bad AS RANGE (subtype_diff=float8mi)', '42601')
            check('CREATE TYPE bad AS RANGE (subtype=float8, collation="C")', '42809')
            check('CREATE TYPE bad AS RANGE (subtype=float8, subtype_diff=fake_diff)', '42883')
            check('CREATE TYPE bad AS RANGE (subtype=float8, xyz=float8mi)', '42601')
            check("SELECT '[0,1]'::float8range::other", '42846')
            check("SELECT '[a,b]'::float8range", '22P02')
            check("SELECT '[z,a]'::textrange", '22000')
            check("SELECT '[a,b'::textrange", '22P02')
            check("CREATE TABLE periods (n int, f float8range, s public.textrange)")
            check("""INSERT INTO periods VALUES
                (1,'(1.500,3.75]','["a,b","b c"]'),
                (2,'[0,0]','["","a")'),
                (3,'[-Infinity,NaN)','[Z,a)'),
                (4,'(1,1)','(,)'),
                (5,NULL,NULL),
                (6,'empty','["a""a","b]b"]')""")
            if native:
                for sql in ['CREATE TYPE bad AS RANGE (subtype=int4)',
                            'CREATE TYPE bad AS RANGE (subtype=text)',
                            'CREATE TYPE bad AS RANGE (subtype=text,collation="POSIX")']:
                    assert error_code(query(client, sql)) == '0A000', sql
        check("SELECT t.typname,t.typinput,t.typtype,r.rngsubtype,r.rngcollation,r.rngsubdiff "
              "FROM pg_type t JOIN pg_range r ON t.oid=r.rngtypid "
              "WHERE t.typname IN ('float8range','textrange','other') ORDER BY t.typname")
        check("SELECT n,f,s FROM periods ORDER BY f,s,n")
        check("SELECT f::text,s::text FROM periods ORDER BY n")
        check(r"""SELECT '["a\\b","c(d"]'::textrange, '[-1e-11,1e25)'::float8range""")
        for name, text in [('float8range', b'(-5.25,1.5]'), ('textrange', b'["a,b",z)')]:
            oid = int(rows(query(client, f"SELECT oid FROM pg_type WHERE typname='{name}'"))[0][0])
            if not restart:
                assert str(oid) != aborted_oid
            identities[name] = oid
            check(f"SELECT range_in('{text.decode()}',{oid},-1)")
            results[-1] = (name, *results[-1][1:])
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
    return results, identities


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected, identities = observe(pg.port)
            after, restored = observe(pg.port, True)
            assert restored == identities
            expected += after
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    values, oids = observe(server.port, restart, True)
                    if restart:
                        assert oids == before
                    else:
                        before = oids
                    actual += values
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
        print(len(expected), 'user range comparisons matched per layout')
