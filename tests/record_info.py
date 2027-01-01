"""Compare statement trigger record formatting with PostgreSQL."""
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
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            messages = [(e['fields']['S'], e['fields']['C'], e['fields']['M'])
                        for e in events if e['tag'] == 'N']
            results.append((sql, rows(events), code, messages))

        check("CREATE TABLE log_source(id int, payload text)")
        check("CREATE TABLE stage(k int)")
        check("""CREATE FUNCTION summarize() RETURNS trigger LANGUAGE plpgsql AS $$
                 DECLARE current_row record;
                 BEGIN
                    WITH recent AS (
                      SELECT id, payload AS msg, id > 0 AS valid
                      FROM log_source ORDER BY id DESC)
                    SELECT INTO current_row (to_jsonb(t)) AS document FROM recent t;
                    RAISE INFO 'summary %% %', current_row.document::text;
                    SELECT INTO current_row id, payload FROM log_source ORDER BY id;
                    RAISE INFO 'first % %', current_row.id, current_row.payload;
                    RETURN NULL;
                 END; $$""")
        check("CREATE TRIGGER summarize_stage AFTER TRUNCATE ON stage FOR EACH STATEMENT "
              "EXECUTE FUNCTION summarize()")
        check("TRUNCATE stage")
        check("INSERT INTO log_source VALUES (10, 'one'), (11, 'two')")
        check("TRUNCATE stage")
        check("INSERT INTO log_source VALUES (12,NULL)")
        check("TRUNCATE stage")
        check("DROP TABLE stage")
        check("DROP FUNCTION summarize()")
        check("DROP TABLE log_source")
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
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'record trigger observations matched PostgreSQL')
