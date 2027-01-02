"""Compare anonymous exception rollback and index visibility across restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False, native=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            result = query(client, sql)
            assert error_code(result) == code, (sql, result)
            errors = [(e['fields']['C'], e['fields']['M']) for e in result if e['tag'] == 'E']
            records.append((sql, rows(result), errors))

        if not restart:
            check('CREATE TABLE nested (id int PRIMARY KEY, t text)')
            check('CREATE INDEX nested_plain ON nested (id)')
            check('CREATE TABLE log_rows (id int)')
            check("INSERT INTO nested VALUES (0,'original')")
            check('SET enable_seqscan = off')
            check('SET enable_bitmapscan = off')
            check('SET enable_indexonlyscan = off')
            check("""DO $$ BEGIN FOR n IN 1..10 LOOP
                BEGIN
                    IF EXISTS (SELECT * FROM nested WHERE id>0) THEN
                        RAISE data_corrupted USING MESSAGE='leaked keys';
                    END IF;
                    INSERT INTO nested SELECT v.k,'aborted' FROM generate_series(1,30) v(k);
                    INSERT INTO log_rows VALUES (-n);
                    RAISE reading_sql_data_not_permitted USING MESSAGE='discard';
                EXCEPTION WHEN reading_sql_data_not_permitted THEN
                    INSERT INTO log_rows VALUES (n);
                END;
            END LOOP; END $$""")
            check("SELECT * FROM nested ORDER BY id")
            check("SELECT * FROM log_rows ORDER BY id")
            check("""DO $$ BEGIN FOR i IN 1..3 LOOP
                INSERT INTO nested VALUES (i,'kept');
                BEGIN
                    INSERT INTO nested VALUES (i+10,'rolled back');
                    INSERT INTO nested VALUES (i,'duplicate');
                EXCEPTION WHEN unique_violation THEN
                    INSERT INTO log_rows VALUES (i+10);
                END;
                BEGIN
                    IF NOT EXISTS (SELECT 1 FROM nested WHERE id=1) THEN
                        RAISE EXCEPTION 'missing row';
                    END IF;
                    INSERT INTO nested VALUES (i+20,'kept');
                EXCEPTION WHEN unique_violation THEN NULL; END;
            END LOOP; END; $$""")
            check("SELECT id FROM nested WHERE id>0 ORDER BY id")
            check("""DO $$ BEGIN FOR j IN 1..2 LOOP
                INSERT INTO nested VALUES (j+50,'uncaught');
                BEGIN
                    RAISE data_corrupted USING MESSAGE='uncaught';
                EXCEPTION WHEN raise_exception THEN NULL; END;
            END LOOP; END $$""", 'XX001')
            check("SELECT * FROM nested WHERE id>50")
            check("DO $$ BEGIN FOR n IN 5..1 LOOP RAISE EXCEPTION 'wrong order'; END LOOP; END $$")
            check("CREATE TABLE churn(id int PRIMARY KEY)")
            check("CREATE UNIQUE INDEX churn_unique ON churn(id)")
            check("""DO $$BEGIN FOR n IN 1..2048 LOOP
                DELETE FROM churn;
                INSERT INTO churn SELECT 1;
            END LOOP; END$$""")
            check("SELECT id FROM churn ORDER BY id")
            check("INSERT INTO churn VALUES(2),(3),(4)")
            check("""DO $$BEGIN FOR n IN 1..2 LOOP
                DELETE FROM churn WHERE id=n;
                BEGIN
                    DELETE FROM churn WHERE id=4;
                    RAISE EXCEPTION 'restore';
                EXCEPTION WHEN raise_exception THEN NULL; END;
            END LOOP; END$$""")
            check("""DO $$BEGIN FOR n IN 1..2 LOOP
                DELETE FROM churn RETURNING id;
            END LOOP; END$$""", "42601")
            if native:
                for sql in [
                    "DO $$BEGIN FOR n IN 1..2049 LOOP NULL; END LOOP; END$$",
                    "DO $$BEGIN FOR n IN 1..1000 LOOP " +
                    "INSERT INTO log_rows VALUES(99); " * 5 + "END LOOP; END$$",
                ]:
                    assert error_code(query(client, sql)) == '54000'
            check('BEGIN')
            check("""DO $$ BEGIN FOR n IN -2..-1 LOOP INSERT INTO log_rows VALUES (n);
                  END LOOP; END $$""")
            check("SELECT id FROM log_rows WHERE id<0 ORDER BY id")
            check('ROLLBACK')
            check("RESET ALL")
        check('SELECT id FROM churn ORDER BY id')
        check('SELECT * FROM log_rows ORDER BY id')
        check('SELECT * FROM nested ORDER BY id')
    return records


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-aborted-') as temp:
        root = Path(temp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, restart=True)
        finally:
            pg.kill()
        for layout in ('append', 'preallocated'):
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout)
                try:
                    actual.extend(observe(server.port, restart, native=True))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'subtransaction observations matched PostgreSQL')
