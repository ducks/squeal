"""Compare ordered lag windows with PostgreSQL 18.7."""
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
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            records.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE series_data (n int, label text, ts timestamptz)")
        check("INSERT INTO series_data VALUES (3,'c','2024-04-01 01:23:00+00'),"
              "(2,NULL,'2024-04-01 00:00:00+00'), (1,'a',NULL), (NULL,'d',NULL)")
        check("SELECT n,label,lag(label) OVER (ORDER BY n) AS prior FROM series_data")
        check("SELECT n,lag(ts) OVER (ORDER BY n DESC NULLS LAST) FROM series_data")
        check("SELECT lag(label) OVER (ORDER BY n NULLS FIRST) FROM series_data")
        check("SELECT lag(n) OVER (ORDER BY n DESC) AS p FROM series_data ORDER BY p")
        check("SELECT n,lag(label) OVER (ORDER BY n) FROM series_data WHERE n<>2 "
              "ORDER BY n DESC LIMIT 1 OFFSET 1")
        check("SELECT lag(label) OVER (ORDER BY n) FROM series_data WHERE false")
        check("SELECT n, lag(n) OVER (ORDER BY n) FROM series_data LIMIT 0")
        check("SELECT n,pg_catalog.lag(n) OVER (ORDER BY n) FROM series_data")
        check("SELECT lag(n) FROM series_data", "42809")
        check("SELECT lag(n) OVER () FROM series_data")
        check("SELECT lag(missing) OVER (ORDER BY n) FROM series_data", "42703")
        check("SELECT lag(n) OVER (ORDER BY missing) FROM series_data", "42703")
        check("""WITH timeline AS (
                 SELECT y,ts AS ts,lag(ts) OVER (ORDER BY y) AS prev_ts
                 FROM (SELECT y,y*2 AS ts FROM generate_series(10888-2026,1970-2026,-1) y)
                 ) SELECT y,ts,prev_ts FROM timeline WHERE ts<prev_ts""")
        check("""WITH timeline AS (
                 SELECT y,ts AS ts,lag(ts) OVER (ORDER BY y) AS prev_ts
                 FROM (SELECT y,CASE WHEN y=1 THEN '2020-01-01'::timestamptz ELSE
                       '2019-12-31'::timestamptz END AS ts FROM generate_series(1,5) y)
                 ) SELECT y,ts,prev_ts FROM timeline WHERE ts<prev_ts""")
        check("""WITH previous AS (
                 SELECT y,v,lag(v) OVER (ORDER BY y) AS prior
                 FROM (SELECT y,y*3 AS v FROM generate_series(1,10000) y)
                 ) SELECT y,v,prior FROM previous WHERE y=10000""")
        volatile = """WITH timeline AS (
                    SELECT y,v,lag(v) OVER (ORDER BY y) AS previous
                    FROM (SELECT y,random() AS v FROM generate_series(5,1,-1) y)
                    ) SELECT y,v,previous FROM timeline ORDER BY y"""
        events = query(client, volatile)
        assert error_code(events) is None, events
        values = rows(events)
        assert [r[0] for r in values] == ['1', '2', '3', '4', '5'], values
        assert [r[2] for r in values] == [None] + [r[1] for r in values[:-1]], values
        sql="SELECT n,lag(label) OVER (ORDER BY n) FROM series_data WHERE n>$1 ORDER BY 1"
        record('parse', client.named_parse(sql,'lagged'))
        record('describe', client.named_describe('lagged'))
        for value in (b'0',b'1'):
            record('bind',client.named_bind('lagged',values=(value,)))
            record('execute',client.named_execute())
            client.sync()
        if native:
            for body in ["lag(n,2) OVER (ORDER BY n)",
                         "lag(n) OVER (ORDER BY n,ts)", "lag(n) OVER (PARTITION BY ts ORDER BY n)",
                         "lag(n) OVER (ORDER BY n),row_number() OVER ()"]:
                assert error_code(query(client,f"SELECT {body} FROM series_data"))=='0A000',body
            large="SELECT lag(i) OVER (ORDER BY i) FROM generate_series(1,10001) i"
            assert error_code(query(client,large))=='54000'
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-ordered-lag-') as temp:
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
        print(len(expected), 'ordered lag observations matched PostgreSQL')


if __name__ == '__main__':
    main()
