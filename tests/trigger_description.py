"""Compare trigger_description with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE facts(id int)")
        check("CREATE TRIGGER skip BEFORE UPDATE ON facts FOR EACH ROW "
              "EXECUTE FUNCTION suppress_redundant_updates_trigger()")
        check("SELECT tgname,tgenabled,tgisinternal,pg_get_triggerdef(oid),pg_get_triggerdef(oid,true) "
              "FROM pg_trigger WHERE tgrelid='facts'::regclass")
        check("SELECT pg_get_triggerdef(0)")
        check("CREATE FUNCTION record_event() RETURNS trigger AS $$ BEGIN RETURN NEW; END $$ LANGUAGE plpgsql")
        check("CREATE TRIGGER record_change AFTER INSERT OR UPDATE OR DELETE ON facts FOR EACH ROW EXECUTE FUNCTION record_event()")
        check("SELECT tgname,pg_get_triggerdef(oid,true) FROM pg_trigger WHERE tgrelid='facts'::regclass ORDER BY 1")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-prepare-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'trigger_description observations matched PostgreSQL')


if __name__ == '__main__':
    main()
