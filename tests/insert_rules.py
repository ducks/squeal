"""Compare cross-table INSERT rule definitions and effects with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, rows(events), [e['command'] for e in events if e['tag'] == 'C']))

        definitions = ("SELECT rulename, ev_type, pg_catalog.pg_get_ruledef(oid,true) "
                       "FROM pg_catalog.pg_rewrite WHERE ev_class='shipments'::regclass ORDER BY rulename")
        if not restart:
            check("CREATE TYPE parcel AS (weight int, tags text[])")
            check("CREATE TABLE logbook (id int, item parcel, batch parcel[])")
            check("CREATE TABLE shipments (qty bigint, label text)")
            check("CREATE ROLE observer")
            check("SET ROLE observer")
            check("CREATE RULE unauthorized AS ON INSERT TO shipments DO ALSO "
                  "INSERT INTO logbook (id) VALUES (new.qty)", '42501')
            check("RESET ROLE")
            check("CREATE RULE bad_field AS ON INSERT TO shipments DO ALSO "
                  "INSERT INTO logbook (id) VALUES (new.missing)", '42703')
            check("CREATE RULE bad_target AS ON INSERT TO shipments DO ALSO "
                  "INSERT INTO logbook (missing) VALUES (new.qty)", '42703')
            check("CREATE RULE tag AS ON INSERT TO shipments DO ALSO "
                  "INSERT INTO logbook (item.tags[1],item.tags[2]) VALUES (new.qty,new.label)")
            check("CREATE RULE pack AS ON INSERT TO shipments DO ALSO "
                  "INSERT INTO logbook (batch[1].weight,batch[1].tags[2]) "
                  "VALUES (1,'can''t'),(new.qty,new.label)")
            check("CREATE RULE record_qty AS ON INSERT TO shipments DO ALSO "
                  "INSERT INTO logbook (batch[1].weight,batch[1].tags[2]) SELECT new.qty,new.label")
            check(definitions)
            check("INSERT INTO shipments VALUES (4,'new') RETURNING *")
            check("SELECT * FROM logbook")
            check("BEGIN")
            check("INSERT INTO shipments VALUES (7,'blue')")
            check("ROLLBACK")
            check("DROP TABLE logbook", '2BP01')
        else:
            check(definitions)
            check("SELECT * FROM logbook")
            check("INSERT INTO shipments VALUES (9,'red'),(11,'green') RETURNING *")
            check("SELECT * FROM logbook")
            check("ALTER TABLE logbook RENAME TO history")
            check(definitions)
            check("INSERT INTO shipments VALUES (15,'renamed')")
            check("SELECT * FROM history")
            check("ALTER TABLE history RENAME TO logbook")
            check("DROP RULE pack ON shipments")
            check(definitions)
            check("CREATE TABLE ledger (n bigint PRIMARY KEY)")
            check("CREATE RULE post AS ON INSERT TO shipments DO ALSO "
                  "INSERT INTO ledger (n) VALUES (new.qty)")
            check("INSERT INTO shipments VALUES (12,'test'),(12,'duplicate')", '23505')
            check("SELECT * FROM ledger")
            check("SELECT * FROM shipments")
            check("SELECT * FROM logbook")
            check("DROP TABLE shipments")
            check("DROP TABLE logbook")
    return results


def native_guards(port):
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            return rows(events)

        check("CREATE TEMP TABLE ledger (n bigint)")
        check("CREATE RULE shadow AS ON INSERT TO shipments DO ALSO "
              "INSERT INTO ledger (n) VALUES (new.qty)", "0A000")
        check("CREATE RULE cycle AS ON INSERT TO logbook DO ALSO "
              "INSERT INTO shipments (qty) VALUES (new.id)", "0A000")
        assert check("SELECT rulename FROM pg_rewrite WHERE ev_class='logbook'::regclass") == []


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
                    if not restart:
                        native_guards(server.port)
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'INSERT rule observations matched PostgreSQL')
