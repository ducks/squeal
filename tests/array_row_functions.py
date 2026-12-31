"""Compare correlated array constructors with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((sql, code))
                return
            columns = [(c['name'], c['oid'], c['length'], c['modifier'])
                       for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, columns, rows(events)))

        check("CREATE TABLE inputs (id int, vals int[], modes text[])")
        check("INSERT INTO inputs VALUES (1,'{3,NULL,5,3}','{i,b,o,v}'),"
              "(2,NULL,NULL),(3,'{}',NULL),(4,'{4,8}',NULL),(5,'{10,11}','{o,NULL}')")
        unpack = "ARRAY(SELECT unnest(vals))"
        filtered = ("ARRAY(SELECT vals[i] FROM generate_series(1,array_length(vals,1)) g(i) "
                    "WHERE modes IS NULL OR modes[i] IN ('i','b','v'))")
        check(f"SELECT id,{unpack},{filtered} FROM inputs ORDER BY id")
        check(f"SELECT id FROM inputs WHERE {unpack} <> {filtered} ORDER BY id")
        check("SELECT id, ARRAY(SELECT g.j + id FROM generate_series(id,1,-2) g(j)) "
              "FROM inputs ORDER BY id")
        check("SELECT ARRAY(SELECT unnest('23 25'::oidvector))")
        check("SELECT ARRAY(SELECT unnest('[0:1]={3,5}'::int[]))")
        check("SELECT ARRAY(SELECT n FROM generate_series(1,2,0) g(n))", "22023")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-arrays-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
            with closing(Client(sq.port)) as client:
                sql = "SELECT ARRAY(SELECT j FROM generate_series(1,10001) g(j) WHERE false)"
                assert error_code(query(client, sql)) == "0A000"
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'array observations matched PostgreSQL')
