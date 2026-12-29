"""Compare boolean aggregation and Roman numeral conversion with PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, code or frames(events)))

        check("CREATE TABLE flags (k int, v boolean)")
        totals = "bool_and(v),every(v),bool_or(v)"
        check(f"SELECT {totals} FROM flags")
        check("INSERT INTO flags VALUES (1,true),(1,NULL),(1,true),(2,false),(2,NULL),"
              "(3,true),(3,false),(4,NULL),(4,NULL),(5,false),(5,true)")
        check(f"SELECT {totals} FROM flags")
        check(f"SELECT k+0 AS g,{totals} FROM flags GROUP BY k ORDER BY g")
        check("SELECT k+0 AS g FROM flags GROUP BY k HAVING every(v) ORDER BY g")
        check("SELECT coalesce(bool_and(v),true),every(v) IS NULL FROM flags WHERE k=4")
        check("SELECT bool_and(v) FILTER (WHERE k=1),every(v) FILTER (WHERE k=2),"
              "bool_and(v) FILTER (WHERE false),every(v) FILTER (WHERE NULL) FROM flags")
        check("SELECT bool_and(v) AND bool_or(v), NOT every(v) FROM flags")
        check("SELECT pg_catalog.bool_and(true), pg_catalog.every('no'), bool_and(NULL)")
        check("SELECT every(10/i>0) FILTER (WHERE i<>0) FROM generate_series(0,3) i")
        check("SELECT bool_and(1/i>1) FROM generate_series(-1,0) i", "22012")
        check("SELECT every(1)", "42883")
        check("SELECT bool_and(true,false)", "42883")
        check("SELECT bool_and(every(v)) FROM flags", "42803")
        check("SELECT k FROM flags WHERE every(v)", "42803")
        check("SELECT every(v) FILTER (WHERE k) FROM flags", "42804")
        for output in (0, 1):
            sql = "SELECT bool_and($1::boolean),every($1::boolean) FROM flags"
            results.append((sql, _conversation(client, sql, 16, b't', 0, output)))

        # Compare the actual formatted strings too, so matching encoder and
        # decoder errors cannot compensate for each other.
        for first in range(1, 4000, 50):
            last = min(first + 49, 3999)
            check(f"SELECT to_char(i,'RN'),to_char(i,'fmrn') FROM generate_series({first},{last}) i")
        check("""WITH rows AS
  (SELECT i, to_char(i, 'RN') AS roman FROM generate_series(1, 3999) AS i)
SELECT
  bool_and(to_number(roman, 'RN') = i) as valid
FROM rows;""")
        check("SELECT every(to_number(to_char(i, 'fmrn'), 'rn') = i) "
              "FROM generate_series(1,3999) i")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-bool-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'boolean aggregate and Roman numeral checks matched PostgreSQL')
