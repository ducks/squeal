"""Compare CASE, constant filters and array concatenation with PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    records = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, [e.get("fields") for e in events])
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            records.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE readings (i int, f float8)")
        check("CREATE TABLE pairs (id int, v int)")
        check("INSERT INTO readings VALUES (1, 4.5), (2, NULL), (3, -0.5)")
        check("INSERT INTO pairs VALUES (1, 7), (2, 8), (2, 9), (4, NULL)")
        check("SELECT CASE WHEN i=100 THEN 42/0 ELSE i END FROM readings", "22012")
        check("SELECT CASE i WHEN 100 THEN 2/0 ELSE 9 END FROM readings", "22012")
        check("SELECT CASE WHEN 1=0 THEN 1/0 WHEN 1=1 THEN 1 ELSE 2/0 END")
        check("SELECT CASE 2 WHEN 3 THEN 1/0 WHEN 2 THEN 7 ELSE 1/0 END")
        check("SELECT CASE WHEN false THEN CASE WHEN true THEN 1/0 END ELSE 8 END")
        check("SELECT CASE WHEN i=0 THEN 1/i ELSE i END FROM readings")
        for condition in ["NULLIF(2, 3) = 3", "NULLIF(5,5) IS NOT NULL",
                          "NULLIF(9, NULL) = 2", "false"]:
            check("EXPLAIN (COSTS OFF) SELECT * FROM readings WHERE " + condition)
            check("SELECT * FROM readings WHERE " + condition)
        check("SELECT count(*) FROM readings WHERE false")
        check("SELECT coalesce(r.f,p.id,p.v), nullif(r.i,p.id) FROM readings r, pairs p")
        check("UPDATE readings SET i=CASE WHEN p.id>0 THEN -p.v ELSE p.id END "
              "FROM pairs p WHERE p.id=readings.i AND p.id=1")
        check("SELECT * FROM readings")
        check("SELECT ARRAY[1,2] || ARRAY[3,NULL]")
        check("SELECT NULL::int[] || ARRAY[2], ARRAY[4] || NULL::int[]")
        check("SELECT '{}'::int[] || ARRAY[1], ARRAY[2] || '{}'::int[]")
        check("SELECT '[0:1]={1,2}'::int[] || '{3,4}'::int[]")
        check("SELECT '{{1,2}}'::int[] || '{{3,4}}'::int[]")
        check("CREATE TABLE matrices (m int[])")
        check("INSERT INTO matrices VALUES ('{{1,2}}')")
        check("SELECT m || '{{3}}'::int[] FROM matrices", "2202E")
        check("CREATE TYPE hue AS ENUM ('red','blue')")
        check("SELECT CASE 'a'::text WHEN 'a' THEN ARRAY['x','y'] || "
              "enum_range(NULL::hue)::text[] ELSE ARRAY['z'] END")
        if native:
            assert error_code(query(client, "SELECT '{{1}}'::int[] || '{2}'::int[]")) == '0A000'
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-case-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port, native=True)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'case query observations matched PostgreSQL')


if __name__ == '__main__':
    main()
