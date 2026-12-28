"""Compare cursor setup and dynamic CLOSE with PostgreSQL."""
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
            results.append((sql, fields, rows(events), [e['command'] for e in events if e['tag']=='C'], code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)


        check("CREATE TABLE samples (v int) PARTITION BY RANGE(v)")
        check("CREATE TABLE samples_p PARTITION OF samples FOR VALUES FROM (4) TO (15)")
        check("CREATE TABLE samples_q PARTITION OF samples FOR VALUES FROM (15) TO (20)")
        check("INSERT INTO samples VALUES (7),(8),(9)")
        check("""CREATE FUNCTION dispatch(command text, wait bool) RETURNS int
        LANGUAGE plpgsql VOLATILE AS $$
        BEGIN
          IF NOT wait OR EXISTS (SELECT 1 FROM pg_cursors WHERE name = 'meter') THEN
            EXECUTE command;
          END IF;
          RETURN 9;
        END $$""")
        check("CREATE FUNCTION threshold(cmd text,b bool) RETURNS int LANGUAGE sql STABLE AS $$ SELECT dispatch(cmd,b) $$")
        check("BEGIN")
        check("DECLARE spare CURSOR FOR SELECT v FROM samples")
        check("SELECT name FROM pg_cursors ORDER BY name")
        check("SELECT dispatch('CLOSE spare', true)")
        check("SELECT name FROM pg_cursors ORDER BY name")
        check("SELECT dispatch('CLOSE spare', false)")
        check("SELECT count(*) FROM pg_cursors")
        check("ROLLBACK")
        for command in ('CLOSE meter','CLOSE ALL'):
            check("BEGIN")
            check("DECLARE spare CURSOR FOR SELECT v FROM samples")
            sql = f"""DO $$ DECLARE ptr refcursor := 'meter'; BEGIN
                OPEN ptr FOR SELECT v FROM samples WHERE v < threshold('{command}',true) + 1;
            END $$"""
            if command=='CLOSE ALL':
                check(sql)
                check("SELECT name FROM pg_cursors ORDER BY name")
                check("FETCH ALL FROM meter")
            else:
                check(sql,"24000")
            check("ROLLBACK")
        check("CREATE FUNCTION attempt() RETURNS int LANGUAGE plpgsql STABLE AS $$ DECLARE k refcursor := 'locked'; BEGIN OPEN k FOR SELECT * FROM samples FOR UPDATE; RETURN 5; END $$")
        check("BEGIN")
        check("SAVEPOINT recover")
        check("SELECT attempt()", "0A000")
        check("ROLLBACK TO recover")
        check("SELECT count(*) FROM pg_cursors")
        check("COMMIT")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-sql-cursors-') as temp:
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
        print(len(expected), 'portal startup observations matched PostgreSQL')


if __name__ == '__main__':
    main()
