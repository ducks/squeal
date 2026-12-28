"""Compare IPv4 and IPv6 operations with PostgreSQL."""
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

        for value in ("192.168.2.133/25", "1.2.3.4", "::ffff:1.2.3.4/126", "2001:db8::1/65"):
            ip = f"'{value}'::inet"
            check(f"SELECT host({ip}), family({ip}), abbrev({ip}), broadcast({ip}), network({ip})")
            check(f"SELECT netmask({ip}), hostmask({ip}), ~{ip}, {ip}+3, {ip}-3, {ip}-network({ip})")
            check(f"SELECT {ip} <<= network({ip}), {ip} >> {ip}, {ip} && {ip}, {ip} << {ip}")
            check(f"SELECT {ip} & network({ip}), {ip} | network({ip}), inet_merge({ip}, {ip}+3)")
            check(f"SELECT set_masklen({ip}, -1), set_masklen(network({ip}), 12)")
        check("SELECT set_masklen('192.168.1.1'::inet, 33)", "22023")
        check("SELECT '255.255.255.255'::inet + 1", "22003")
        check("SELECT '::'::inet - 1", "22003")
        check("SELECT inet_merge('::1'::inet, '1.2.3.4'::inet)", "22023")
        check("SELECT '::1'::inet - '1.2.3.4'::inet", "22023")
        check("SELECT '::1'::inet - '2001::'::inet", "22003")
        check("SELECT 'ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff'::inet + 1", "22003")
        check("SELECT NULL::inet + 4, NULL::inet >> NULL::cidr, network(NULL::inet)")
        check("CREATE TABLE hosts(c cidr, i inet)")
        check("INSERT INTO hosts VALUES ('10', '10.0.0.1'),('127.0', '127.1.2.3/8')")
        check("SELECT c, i, c >>= i, i << c, c = i, c < i, c <> i, masklen(c), abbrev(c) FROM hosts ORDER BY i")
        check("SELECT min(c), max(c), min(i), max(i) FROM hosts")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-inet-operators-') as temp:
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
        print(len(expected), 'network operation observations matched PostgreSQL')


if __name__ == '__main__':
    main()
