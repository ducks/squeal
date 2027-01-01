"""Compare domain column cascade notices, rollback and restart with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False, native=False):
    records = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T'
                      for c in e['columns']]
            messages = [(e['tag'], e['fields']['C'], e['fields']['M'],
                         e['fields'].get('H'), e['fields'].get('D'))
                        for e in events if e['tag'] in ('N', 'E')]
            # PostgreSQL may send a RowDescription before an execution error.
            records.append((sql, fields if code is None else None, rows(events), messages))

        def inspect():
            check("SELECT count(*) FROM pg_attribute WHERE attrelid='yard.data'::regclass "
                  "AND attnum>0 AND NOT attisdropped")
            check("SELECT count(*) FROM pg_type WHERE typnamespace='yard'::regnamespace "
                  "AND typname='measure'")
            check("SELECT count(*) FROM yard.data")

        if not restart:
            check("CREATE SCHEMA yard")
            check("CREATE DOMAIN yard.measure AS int")
            check("CREATE TABLE yard.data (id yard.measure)")
            inspect()
            check("DROP DOMAIN yard.measure", "2BP01")
            check("BEGIN")
            check("DROP DOMAIN yard.measure CASCADE")
            inspect()
            check("ROLLBACK")
            inspect()
            check("DROP DOMAIN yard.measure CASCADE")
            inspect()
        else:
            inspect()
            check("CREATE DOMAIN yard.measure AS int")
            check("CREATE TABLE yard.more (keep int, id yard.measure)")
            check("DROP DOMAIN yard.measure CASCADE")
            check("INSERT INTO yard.more VALUES (3)")
            check("SELECT * FROM yard.more")
            if native:
                for decl, insert in [("id yard.measure, keep int", False),
                                     ("id yard.measure", True)]:
                    check_domain = query(client, "CREATE DOMAIN yard.measure AS int")
                    assert error_code(check_domain) is None, check_domain
                    created = query(client, f"CREATE TABLE yard.guard ({decl})")
                    assert error_code(created) is None, created
                    if insert:
                        assert error_code(query(client, "INSERT INTO yard.guard VALUES (4)")) is None
                    events = query(client, "DROP DOMAIN yard.measure CASCADE")
                    assert error_code(events) == '0A000' and all(e['tag'] != 'N' for e in events), events
                    result = query(client, "SELECT id FROM yard.guard")
                    assert error_code(result) is None and rows(result) == ([['4']] if insert else [])
                    assert error_code(query(client, "DROP TABLE yard.guard")) is None
                    assert error_code(query(client, "DROP DOMAIN yard.measure")) is None
    return records
if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-domain-cascade-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in [False, True]:
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart, True))
                finally:
                    server.kill()
            for pair in zip(expected, actual, strict=True):
                assert pair[0] == pair[1], pair
        print(len(expected), 'scoped domain column cascade comparisons per WAL layout matched PostgreSQL')
