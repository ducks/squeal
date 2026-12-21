"""View DDL qualification; view SELECT expansion is a separate gate."""
import json
import tempfile
from pathlib import Path

from copy_cases import error_code, query
from disabled_timeout import normalized
from search_path_reference import NamedClient
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'conversations': 0, 'sqlstate_checks': 0, 'view_reads_qualified': False}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            def compare(sql):
                events = [query(c, sql) for c in clients]
                assert all(error_code(e) is None for e in events), (sql, events)
                assert normalized(events[0]) == normalized(events[1]), (sql, events)
                report['conversations'] += 1

            def failure(sql, code):
                for client in clients:
                    events = query(client, sql)
                    assert error_code(events) == code, (sql, events)
                report['sqlstate_checks'] += 1

            compare('CREATE TABLE items (id int, label text)')
            compare("INSERT INTO items VALUES (1,'first')")
            compare('CREATE VIEW visible_items AS SELECT id,label FROM items')
            compare("SELECT 'visible_items'::regclass")
            compare("COMMENT ON VIEW visible_items IS 'view documentation'")
            compare("COMMENT ON COLUMN visible_items.id IS 'identifier'")
            # Computed outputs avoid claiming the existing catalog column-origin gap.
            descriptions = "SELECT coalesce(description,NULL) AS description,coalesce(objsubid,NULL) AS objsubid FROM pg_description WHERE objoid=('visible_items'::regclass)::oid ORDER BY objsubid"
            compare(descriptions)
            failure("COMMENT ON VIEW items IS 'wrong kind'", '42809')
            failure("COMMENT ON TABLE visible_items IS 'wrong kind'", '42809')
            failure('CREATE VIEW visible_items AS SELECT 1', '42P07')
            failure('DROP TABLE items', '2BP01')
            failure('DROP TABLE visible_items', '42809')
            failure('DROP SEQUENCE visible_items', '42809')
            failure('CREATE OR REPLACE VIEW items AS SELECT 1', '42809')
            compare('CREATE OR REPLACE VIEW visible_items AS SELECT id,label,1 AS extra FROM items')
            compare(descriptions)
            failure('CREATE OR REPLACE VIEW visible_items AS SELECT id,label FROM items', '42P16')
            failure('CREATE OR REPLACE VIEW visible_items AS SELECT id::bigint AS id,label,1 AS extra FROM items', '42P16')
            failure('CREATE VIEW bad AS SELECT id,id FROM items', '42701')
            failure('CREATE VIEW bad (a,b) AS SELECT id FROM items', '42601')
            failure('CREATE VIEW bad AS SELECT absent FROM items', '42703')
            compare('BEGIN')
            compare('DROP VIEW visible_items')
            compare('ROLLBACK')
            compare("SELECT 'visible_items'::regclass")
            compare('BEGIN')
            compare('CREATE OR REPLACE VIEW visible_items AS SELECT id,label,2 AS extra FROM items')
            compare('ROLLBACK')
            compare('DROP VIEW visible_items RESTRICT')
            compare('CREATE VIEW visible_items (renamed) AS SELECT id FROM items')
            compare(descriptions)
            for client in clients:
                events = client.named_parse('CREATE VIEW prepared_view AS SELECT 1 AS id', 'create_view')
                assert error_code(events) is None, events
                client.sync()
            failure("SELECT 'prepared_view'::regclass", '42P01')
            for client in clients:
                assert error_code(client.named_bind('create_view')) is None
                assert error_code(client.named_execute()) is None
                client.sync()
            compare("SELECT 'prepared_view'::regclass")
            compare('DROP VIEW prepared_view')
            compare('DROP VIEW visible_items')
            compare('DROP TABLE items')
            report['prepared_engines'] = 2
        finally:
            for client in clients:
                client.close()
            sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
