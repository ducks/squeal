"""Check row trigger notices on PostgreSQL's simple query protocol."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events)
            messages = [e['fields']['M'] for e in events if e['tag'] == 'N']
            if sql.startswith("COPY"):
                results.append([e['tag'] for e in events])
            results.append((messages, frames(e for e in events if e['tag'] != 'N')))

        check("CREATE TABLE events(k integer, val text)")
        check('''CREATE FUNCTION audit_event() RETURNS trigger AS $$
                 BEGIN
                   IF tg_op IN ('INSERT','UPDATE') THEN
                     RAISE NOTICE '% % %: %', tg_when, tg_op, new.k, new.val;
                     RETURN NEW;
                   ELSE
                     RAISE NOTICE '% % %: %', tg_when, tg_op, old.k, old.val;
                     RETURN OLD;
                   END IF;
                 END $$ LANGUAGE plpgsql''')
        for timing in ('after', 'before'):
            check(f'CREATE TRIGGER audit_{timing} {timing} INSERT OR UPDATE OR DELETE '
                  'ON events FOR EACH ROW EXECUTE PROCEDURE audit_event()')
        check("INSERT INTO events VALUES (3,'first'),(4,NULL)")
        check("UPDATE events SET val = 'second' WHERE k = 4")
        check("COPY (INSERT INTO events VALUES (6, NULL), (7, NULL) RETURNING k) TO STDOUT")
        check("COPY (INSERT INTO events VALUES (5, 'extra') RETURNING k) TO STDOUT")
        check("COPY (UPDATE events SET val = 'last' WHERE k = 5 RETURNING k) TO STDOUT")
        check("COPY (DELETE FROM events WHERE k = 5 RETURNING k) TO STDOUT")
        check("BEGIN")
        check("DELETE FROM events WHERE k = 3")
        check("ROLLBACK")
        check("COPY (SELECT * FROM events ORDER BY k) TO STDOUT")
        check("DROP TABLE events")
        check("DROP FUNCTION audit_event()")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'row trigger checks matched PostgreSQL')
