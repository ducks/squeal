"""Compare datetime field decoding and diagnostics against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield "SET TimeZone = 'America/Los_Angeles'"
    yield "SET DateStyle = 'ISO, MDY'"
    for date in ('20040229', '2004.02.29', '02.29.2004', 'J2453065'):
        for clock in (' 134509+03', 'T134509.125-03', ' 13:45:09.125+03:30'):
            yield f"SELECT timestamptz '{date}{clock}'"
    for literal in ('J2453000+02', 'J2453000.25-02', 'J2453000.75+06:30',
                    'J2453000.123456789123', 'J2453000.25 13:45:00', 'J2453000 T X0123-02',
                    '2004-01-01 allballs', '2004-01-01 04:03:02 MET DST',
                    '2004-01-01 04:03:02 PST DST'):
        yield f"SELECT timestamptz '{literal}'"
    for ty in ('timestamp', 'timestamptz'):
        for literal in ('2004-01-01 -infinity', 'epoch 12:03:00',
                        '-infinity infinity', 'epoch now', '20040229T134509.1234567+03'):
            yield f"SELECT {ty} '{literal}'"
    for ty in ('time', 'timetz'):
        for clock in ('T04', 'T0403', 'T04:03', 'T040302.987', 'T040302.987 -02',
                      'T04:03:02.987+03', 'T040302 America/Los_Angeles',
                      '2004-07-01 T040302 America/Los_Angeles',
                      'J2453000 T040302 America/Los_Angeles'):
            yield f"SELECT {ty} '{clock}'"
    yield "SET DateStyle = 'ISO, DMY'"
    yield "SELECT date '29.02.2004', timestamp '29.02.2004 13:45:09'"


def observe(port):
    results = []
    with closing(Client(port)) as client:
        for sql in statements():
            events = query(client, sql)
            if error_code(events):
                error = next(e['fields'] for e in events if e['tag'] == 'E')
                results.append((sql, tuple(error.get(k) for k in 'CMDPH')))
            else:
                results.append((sql, frames(events)))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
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
        errors = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for a, b in errors:
            print(a[0], a[1], b[1])
        assert not errors, len(errors)
        print(len(actual), 'datetime input comparisons matched PostgreSQL')
