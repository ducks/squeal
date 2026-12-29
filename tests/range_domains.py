"""Compare checked integer range domains and recovered constraints."""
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
            fields = next((e['fields'] for e in events if e['tag'] == 'E'), {})
            result.append((sql, rows(events), error_code(events), fields.get('M'), fields.get('n')))
    return result


def main():
    create = [
        'create domain restrictedrange as int4range check (upper(value) < 10)',
        "select '[4,5)'::restrictedrange @> 7",
        "select '[4,50)'::restrictedrange @> 7",
        "select upper('[1,8]'::restrictedrange), lower('(1,8]'::restrictedrange)",
        "select 7 <@ '[5,8)'::restrictedrange",
        "select '[1,9]'::restrictedrange",
        "select '[1,10)'::int4range::restrictedrange",
        "select '(,)'::restrictedrange, NULL::restrictedrange, 'empty'::restrictedrange",
        "create domain bounded as int4range check (lower(value) >= -4)",
        "select '[-5,2)'::bounded",
        "select '(-5,2)'::bounded",
        "select '(,2)'::bounded",
        "create table probes (r restrictedrange)",
        "insert into probes values ('[4,6)')",
        "insert into probes values ('[4,12)')",
    ]
    recover = [
        'select r from probes',
        "insert into probes values ('[1,99)')",
        "select '[3,9]'::restrictedrange @> 7",
        "drop table probes", "drop domain restrictedrange", "drop domain bounded",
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
        print(len(actual), 'range domain checks matched PostgreSQL across restart')


if __name__ == '__main__':
    main()
