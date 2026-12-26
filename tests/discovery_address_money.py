"""Check canonical network, MAC and C-locale money text against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    tests = [
        ("cidr", "cidr_in", [
            "10", "0", "127.0", "172.16", "192.168", "10/24", "192.168.1.128/25",
            "0xC0a8", "0xabc", "224", "239", "240", "0.0.0.0/0", "255.255.255.255",
            "::/0", "2001:db8::/32", "::ffff:192.0.2.0/120", "2001:0db8:0::1",
        ], ["192.168.1.1/24", "2001:db8::1/64", "::/129", "256.0", "10/33", "0x"], []),
        ("macaddr", "macaddr_in", [
            "08:00:2B:01:02:03", "8:0:2b:1:2:3", "08-00-2b-01-02-03",
            "08002b:010203", "08002b-010203", "0800.2b01.0203", "0800-2b01-0203",
            "  08002B010203 ", "00:00:00:00:00:00",
        ], ["00:00:00:00:00", "zz:00:00:00:00:00", "aabbccddeeffzz", ""],
            ["100:00:00:00:00:00"]),
        ("money", "cash_in", [
            "0", "1.2", "1,234,567.89", "-$123.4567", ".5", "($1.20)", "10.11-",
            "$ 1,000.999", "-0.004", "000.005", "-.005", "1,2,3", "100+",
            "92233720368547758.07", "-92233720368547758.08",
        ], ["1e5", "1 000", "7.5.1", "USD 1"], ["92233720368547758.08", "-92233720368547758.09"]),
    ]
    output = []
    with closing(Client(port)) as client:
        for ty, function, good, invalid, overflow in tests:
            for values, state in [(good, None), (invalid, '22P02'), (overflow, '22003')]:
                for value in values:
                    sql = f"SELECT '{value}'::{ty}, {function}('{value}')"
                    events = query(client, sql)
                    assert error_code(events) == state, (sql, events)
                    columns = [(c['oid'], c['length'], c['modifier']) for event in events
                               if event['tag'] == 'T' for c in event['columns']]
                    if not state:
                        assert rows(events)[0][0] == rows(events)[0][1], (sql, events)
                    output.append((sql, state, rows(events), columns if not state else None))
    return output


def qualify():
    with tempfile.TemporaryDirectory(prefix='squeal-net-money-') as tmp:
        base = Path(tmp)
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
        for x, y in zip(expected, actual, strict=True):
            assert x == y, (x, y)
    print(len(expected), 'address and money comparisons')


if __name__ == '__main__':
    qualify()
