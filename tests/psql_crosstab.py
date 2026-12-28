"""Compare the SQL behind psql crosstab displays with PostgreSQL 18.7."""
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

        check("""CREATE TABLE measures (bucket, item, n, d) AS VALUES
              ('east','',NULL,NULL),
              ('east','alpha',2,'2020-02-29'::date),
              ('east','beta',3,'2020-02-01'),
              ('west',NULL,3,'2021-08-14'),
              ('west','gamma',-4,'2019-01-31'),
              (NULL,NULL,NULL,'2022-12-15')""")
        check("SELECT * FROM measures ORDER BY d")
        check("SELECT bucket, count(*), avg(n), sum(n), string_agg(item, ':') "
              "FROM measures GROUP BY bucket ORDER BY bucket")
        check("SELECT bucket, string_agg(n::text, E'\\n'), string_agg(item, NULL::text) "
              "FROM measures GROUP BY bucket ORDER BY 1")
        check("SELECT EXTRACT(year FROM d), EXTRACT(month FROM d), EXTRACT(day FROM d), "
              "to_char(d,'Mon'), to_char(d,'mon'), to_char(d,'MON') FROM measures ORDER BY d")
        check("SELECT date_part('month', d), extract(quarter FROM d) FROM measures ORDER BY d")
        check("SELECT to_char(d,'Mon') AS m, count(*) FROM measures GROUP BY 1 ORDER BY 1")
        check("SELECT bucket, format('total=%s mean=%s',sum(n),avg(n)::numeric(5,2)) "
              "FROM measures GROUP BY bucket ORDER BY 1")
        check("SELECT avg(n), string_agg(item, ',') FROM measures WHERE false")
        check("SELECT avg(n::smallint), avg(n::bigint) FROM measures")
        check("SELECT avg(n) FROM (VALUES (2),(0),(0)) x(n)")
        check("SELECT avg(n) FROM (VALUES (1),(-1)) x(n)")
        check("SELECT string_agg(item,'') FROM measures")
        check("SELECT bucket, avg(n)::numeric(7,2) FROM measures GROUP BY 1 HAVING avg(n)>0")
        for order in ['ASC','DESC','ASC NULLS FIRST','DESC NULLS LAST']:
            check(f"SELECT bucket, string_agg(item,'/'), row_number() OVER(ORDER BY bucket {order}) AS r "
                  "FROM measures GROUP BY bucket ORDER BY 1")
            check(f"SELECT d, row_number() OVER(ORDER BY d {order}) AS r FROM measures LIMIT 3 OFFSET 1")
        check("SELECT bucket,row_number() OVER(ORDER BY bucket) AS r "
              "FROM measures GROUP BY bucket ORDER BY r DESC")
        check("CREATE TABLE empty AS VALUES (1,'hi'),(NULL,'yo') WITH NO DATA")
        check("SELECT * FROM empty")
        check("SELECT * FROM (VALUES (NULL),(NULL),(5)) AS q(v) ORDER BY v")
        if native:
            for sql in ["SELECT avg(d) FROM measures",
                        "SELECT string_agg(item,bucket) FROM measures",
                        "SELECT to_char(d,'YYYYDDD') FROM measures",
                        "SELECT row_number() OVER (ORDER BY d) FROM measures",
                        "SELECT bucket,row_number() OVER (ORDER BY bucket),row_number() OVER () FROM measures"]:
                assert error_code(query(client, sql)) == '0A000', sql
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-crosstab-') as temp:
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
        print(len(expected), 'crosstab query observations matched PostgreSQL')


if __name__ == '__main__':
    main()
