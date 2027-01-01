"""Compare date offsets, network assignment casts and projected writes."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D')) for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), details))

        if not restart:
            check("SELECT date '2000-02-28' + 1, 1 + date '2000-02-28', date '2000-03-01' - 1")
            check("SELECT date '1999-12-31' + 1::int2, 2::int2 + date '2000-01-01'")
            check("SELECT date '-infinity' + 2147483647, date 'infinity' - 2147483647")
            check("SELECT date '2000-01-01' + 2147483647", "22008")
            check("SELECT date '2000-01-01' - 2147483647", "22008")
            check("SELECT date '2000-01-01' - -2147483648::int4", "22003")
            check("SELECT date '2000-01-01' - (-2147483648)::int4", "22008")
            check("SELECT NULL::date + 3, NULL::integer + date '2001-01-01', date '2000-02-20' - NULL::int")
            check("SELECT inet '192.168.1.9/24'::cidr, cidr '192.168/16'::inet")
            check("CREATE TABLE visits(i int, d date, network cidr, address inet)")
            check("INSERT INTO visits SELECT x,date '2020-02-28' + x, "
                  "inet '10.0.0.254/24' + x, cidr '10.0.0.0/24' FROM generate_series(1,3) t(x)")
            check("INSERT INTO visits VALUES (4,'2001-05-05',inet '2001:db8:1::1/64',cidr '2001:db8::/32')")
            check("INSERT INTO visits VALUES (5,NULL,NULL::inet,NULL::cidr)")
        check("SELECT * FROM visits ORDER BY i")
        if restart:
            check("UPDATE visits SET d=d-1, address=network, network=address")
            check("SELECT * FROM visits ORDER BY i")
            check("INSERT INTO visits SELECT i+10, d+2147483647, address, network FROM visits", '22008')
            check("SELECT count(*) FROM visits")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'date and network assignment observations matched PostgreSQL')
