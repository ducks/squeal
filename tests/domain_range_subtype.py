"""Compare domain range subtypes, catalog dependencies and cascade notices."""
from contextlib import closing
from pathlib import Path
import tempfile
from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, queries):
    result = []
    with closing(NamedClient(port)) as client:
        for sql in queries:
            events = query(client, sql)
            diagnostics = [(e['tag'], tuple(e['fields'].get(k) for k in 'CMDH'))
                           for e in events if e['tag'] in ('E', 'N')]
            result.append((sql, rows(events), error_code(events), diagnostics))
    return result


def main():
    create = [
        "create domain mydomain as int4",
        "create type mydomainrange as range(subtype=mydomain)",
        "select '[4,50)'::mydomainrange @> 7::mydomain",
        "select mydomainrange(1,3), mydomainrange(1::mydomain,4::mydomain,'[]')",
        "create table test_ranges (r mydomainrange)",
        "insert into test_ranges values ('[4,50)'), ('empty')",
    ]
    recover = [
        "select r from test_ranges",
        "select t.typname from pg_type t join pg_range r on t.oid=r.rngsubtype where t.typname = 'mydomain'",
        "select '[4,50)'::mydomainrange @> 100::mydomain",
        "select lower('[4,50)'::mydomainrange)",
        "drop table test_ranges",
        "drop domain mydomain",
        "begin",
        "drop domain mydomain cascade",
        "rollback",
        "select '[4,50)'::mydomainrange @> 7::mydomain",
        "drop domain mydomain cascade",
        "create domain mydomain as int4", "drop domain mydomain",
    ]
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port, create + recover)
        finally:
            pg.kill()
        actual = []
        for batch in (create, recover):
            sq = Server(base / 'store', base)
            try:
                actual.extend(observe(sq.port, batch))
            finally:
                sq.kill()
        failures = [(a,b) for a,b in zip(expected,actual,strict=True) if a != b]
        for a,b in failures:
            print(a,b)
        assert not failures, len(failures)
        print(len(actual), 'domain subtype checks matched PostgreSQL across restart')


if __name__ == '__main__':
    main()
