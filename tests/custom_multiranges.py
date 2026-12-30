"""Compare registered custom multiranges, aggregates and durable rows."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None, ty=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            columns = [c for e in events if e['tag'] == 'T' for c in e['columns']]
            if ty:
                oid = rows(query(client, f"SELECT oid FROM pg_type WHERE typname='{ty}'"))
                assert oid == [[str(columns[0]['oid'])]], (sql, oid, columns)
            results.append((sql, rows(events), [c['name'] for c in columns],
                            [e['command'] for e in events if e['tag'] == 'C'],
                            [e['fields']['M'] for e in events if e['tag'] == 'N'], code))

        if not restart:
            source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql'
            lines = (source / 'multirangetypes.sql').read_text().splitlines()
            check('CREATE TYPE textrange AS RANGE (subtype=text, collation="C")')
            check('\n'.join(lines[572:580]), ty='textmultirange')
            check(next(s for s in (source / 'test_setup.sql').read_text().splitlines()
                       if s.startswith('create type float8range ')))
            for sql in lines[644:649]:
                check(sql)
            for sql in lines[654:658]:
                check(sql)
            for sql in lines[672:681]:
                check(sql, '42710' if '-- should fail' in sql else None)
            check('BEGIN')
            check('CREATE TYPE span AS RANGE(subtype=int)')
            check('SELECT span_multirange(span(1,2))', ty='span_multirange')
            check('ROLLBACK')
            check('SELECT span_multirange()', '42883')
            check('BEGIN')
            check('CREATE TYPE span AS RANGE(subtype=int)')
            check('CREATE TYPE alt AS RANGE(subtype=float8)')
            check('COMMIT')
            check("CREATE TABLE examples (n int, t textmultirange DEFAULT '{[a,c)}', "
                  "f float8multirange, i span_multirange)")
            check("""INSERT INTO examples VALUES
                  (1,default,'{[-Infinity,2.4),[2.4,NaN]}','{[1,2],(2,5)}'),
                  (2,'{["a,b",z],(z,)}','{(1,3),(4,6)}','{[8,9]}'),
                  (3,'{}','{}','{}'), (4,NULL,NULL,NULL)""")
            check("DROP TYPE float8range", '2BP01')
            check("SELECT float8multirange(alt(1,2))", '42883')
            check("SELECT alt_multirange(alt(1,2))", ty='alt_multirange')
        check("SELECT * FROM examples ORDER BY n")
        check("SELECT t @> 'b'::text,f @> 3::float8,i @> 2 FROM examples ORDER BY n")
        for col, ty in [('t', 'textmultirange'), ('f', 'float8multirange'), ('i', 'span_multirange')]:
            check(f"SELECT range_agg({col}),range_intersect_agg({col}) FROM examples", ty=ty)
            check(f"SELECT r FROM examples, LATERAL unnest({col}) AS u(r) ORDER BY r")
        for name, ty, values in [
                ('textrange', 'textmultirange', ['empty', '(,b)', '(b,d)', '[c,)', '[b,b]']),
                ('float8range', 'float8multirange', ['empty', '(-Infinity,3]', '(3,4)', '[5,NaN)']),
                ('span', 'span_multirange', ['empty', '(,2]', '(2,4)', '[7,11]', '(1,3)'])]:
            for a in values:
                for b in values:
                    check(f"SELECT range_agg(r),range_intersect_agg(r) FROM "
                          f"(VALUES ('{a}'::{name}),('{b}'::{name}),(NULL::{name})) v(r)", ty=ty)
            check(f"SELECT range_agg(NULL::{name})", ty=ty)
            check(f"SELECT range_agg('empty'::{name}) WHERE FALSE", ty=ty)
        if restart:
            check('DROP TABLE examples')
            check('DROP TYPE span')
            check('SELECT span_multirange()', '42883')
            check("CREATE TYPE span_multirange AS ENUM ('ok')")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port, False) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                sq = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(sq.port, restart))
                finally:
                    sq.kill()
            bad = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
            assert not bad, bad[:10]
            print(layout, len(actual), 'custom multirange observations matched PostgreSQL')
