"""Compare date order, mixed temporal comparisons and BETWEEN plans."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield "SET TimeZone='America/Los_Angeles'"
    for style in ["US,Postgres", "European,SQL", "SQL,US", "Postgres,DMY",
                  "German", "ISO", "SQL,YMD"]:
        yield f"SET DateStyle='{style}'"
        yield "SHOW DateStyle"
        yield ("SELECT date '2012-12-30', timestamp '2012-12-30 04:05:06.789', "
               "timestamptz '2012-12-30 04:05:06.789-08'")
        yield "SELECT date '0001-12-30 BC'::text, timestamp '0001-12-30 04:05 BC'::text"
    yield "BEGIN"
    yield "SET LOCAL DateStyle='German'"
    yield "SHOW DateStyle"
    yield "ROLLBACK"
    yield "SHOW DateStyle"
    yield "SET DateStyle='Postgres,MDY'"
    yield "CREATE TABLE days(d date)"
    yield "INSERT INTO days VALUES ('2001-03-20'),('1999-10-04'),('2002-02-01'),(NULL)"
    for predicate in ["BETWEEN", "NOT BETWEEN", "BETWEEN SYMMETRIC", "NOT BETWEEN SYMMETRIC"]:
        sql = f"SELECT count(*) FROM days WHERE d {predicate} '2001-03-20' AND '1999-10-04'"
        yield sql
        yield "EXPLAIN (COSTS OFF) " + sql
        yield f"SELECT d {predicate} '2001-03-20' AND NULL FROM days ORDER BY d"
    for ty in ["timestamp", "timestamptz"]:
        yield f"SELECT date '2202020-10-05'::{ty}"
        for stamp in ["2020-01-02", "infinity", "-infinity"]:
            yield (f"SELECT date '2202020-10-05' > {ty} '{stamp}', "
                   f"{ty} '{stamp}' >= date '2202020-10-05', "
                   f"{ty} '{stamp}' = date 'infinity'")
    yield "SET TIME ZONE 'Asia/Tokyo'"
    yield "SELECT date '4714-11-24 BC'::timestamptz"
    for typ in ["date", "timestamp"]:
        yield (f"SELECT {typ} '4714-11-24 BC' < timestamptz '2000-01-01', "
               f"timestamptz '-infinity' < {typ} '4714-11-24 BC'")


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        for sql in statements():
            events = query(client, sql)
            code = error_code(events)
            errors = [e['fields']['M'] for e in events if e['tag'] == 'E']
            assert not code or code == "22008", (sql, events)
            results.append((sql, rows(events), code, errors))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-temporal-') as tmp:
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
        diff = [(x, y) for x, y in zip(expected, actual, strict=True) if x != y]
        assert not diff, (len(diff), diff[:5])
        print(len(actual), 'temporal comparison and formatting observations matched PostgreSQL')
