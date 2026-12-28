"""Compare network scan plans and results with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields if not code else [], rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        check("CREATE TABLE nets (id integer, ip inet)")
        values = [f"({i}, '10.0.0.{i}/28')" for i in range(64)]
        values += [f"({64+i}, '2001:db8::{i:x}')" for i in range(48)]
        values += ["(112, NULL)", "(113, '10.0.0.1/8')", "(114, '10.0.0.1/24')"]
        check("INSERT INTO nets VALUES " + ",".join(values))
        check("SET enable_seqscan = off")
        for method in ("btree (ip)", "gist (ip inet_ops)", "spgist (ip)"):
            check("CREATE INDEX netidx ON nets USING " + method)
            for op in ("<<", "<<="):
                for network in ("10.0.0.0/24", "2001:db8::/123"):
                    sql = f"SELECT ip FROM nets WHERE ip {op} '{network}'::cidr ORDER BY ip"
                    if method.startswith("btree"):
                        check("EXPLAIN (COSTS OFF) " + sql.replace("SELECT ip", "SELECT *").split(" ORDER")[0])
                    else:
                        check("EXPLAIN (COSTS OFF) " + sql)
                    check(sql)
                    check(f"SELECT id FROM nets WHERE ip {op} '{network}'::cidr ORDER BY id")
            check("INSERT INTO nets VALUES (900,'10.0.0.1')")
            check("SELECT ip FROM nets WHERE ip << '10.0.0.0/24'::cidr ORDER BY ip")
            check("DELETE FROM nets WHERE id = 900")
            check("DROP INDEX netidx")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-inet-indexes-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'network index observations matched PostgreSQL')


if __name__ == '__main__':
    main()
