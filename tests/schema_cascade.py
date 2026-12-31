"""Compare schema cascade notices, rollback and restart with PostgreSQL."""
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
            check("SELECT typname FROM pg_type WHERE typnamespace='yard'::regnamespace AND typname IN ('num','pair','intervals','_num','_pair','_intervals') ORDER BY typname")
            check("SELECT id, (p).a, (p).b FROM yard.sample ORDER BY id")
            check("SELECT * FROM yard.sample_view ORDER BY id")
            check("SELECT yard.increment(1)")

        if not restart:
            check("CREATE SCHEMA yard")
            check("CREATE TYPE yard.pair AS (a integer,b text)")
            check("CREATE TABLE yard.sample (id int PRIMARY KEY, p yard.pair)")
            check("INSERT INTO yard.sample VALUES (1,ROW(4,'x')::yard.pair)")
            check("CREATE INDEX sample_i ON yard.sample(id)")
            check("CREATE TABLE yard.root (i int) PARTITION BY RANGE(i)")
            check("CREATE TABLE yard.leaf PARTITION OF yard.root FOR VALUES FROM (0) TO (10) WITH (autovacuum_enabled=false)")
            check("CREATE INDEX root_i ON yard.root(i)")
            check("CREATE SEQUENCE yard.tickets")
            check("CREATE VIEW yard.sample_view AS SELECT id FROM yard.sample")
            check("CREATE DOMAIN yard.num AS int")
            check("CREATE TABLE yard.measure(n yard.num)")
            check("CREATE FUNCTION yard.increment(integer) RETURNS integer LANGUAGE sql AS $$ SELECT $1 + 1 $$")
            check("CREATE DOMAIN yard.intervals AS int4multirange")
            check("CREATE TABLE yard.clone (LIKE yard.sample)")
            check("BEGIN")
            check("DROP SCHEMA yard CASCADE")
            check("ROLLBACK")
            inspect()
        else:
            inspect()
            if native:
                for ty in ['pair', 'num']:
                    create = query(client, f"CREATE TABLE external_data (i yard.{ty})")
                    assert error_code(create) is None, create
                    events = query(client, "DROP SCHEMA yard CASCADE")
                    assert error_code(events) == '2BP01' and all(e['tag'] != 'N' for e in events), events
                    drop = query(client, "DROP TABLE external_data")
                    assert error_code(drop) is None, drop
                    events = query(client, "SELECT id FROM yard.sample")
                    assert rows(events) == [['1']], events
            check("DROP SCHEMA yard CASCADE")
            check("SELECT count(*) FROM pg_namespace WHERE nspname='yard'")
            check("CREATE SCHEMA yard")
            check("CREATE DOMAIN yard.num AS int")
            check("DROP SCHEMA yard CASCADE")
    return records
if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-schema-cascade-') as tmp:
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
        print(len(expected), 'scoped schema cascade comparisons per WAL layout matched PostgreSQL')
