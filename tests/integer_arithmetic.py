"""Check integer arithmetic, overloads, overflow and partial results with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import struct
import tempfile

from copy_cases import query, error_code
from extended_protocol_reference import Client
from int2_cases import check_protocol
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def record(label, events, code=None):
            assert error_code(events) == code, (label, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            params = [e['parameter_oids'] for e in events if e['tag'] == 't']
            messages = [e['fields']['M'] for e in events if e['tag'] == 'E']
            data = [e['value_hex'] for e in events if e['tag'] == 'D']
            results.append((label, fields if not code else [], params, data, code, messages))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        for width in (2, 4, 8):
            ty = f'int{width}'
            top = 1 << (8 * width - 1)
            minimum = f"'{-top}'::{ty}"
            maximum = f"'{top - 1}'::{ty}"
            one = f'1::{ty}'
            check(f'SELECT {minimum} * {one}, {maximum} - {one}, abs({maximum})')
            check(f'SELECT {minimum} * 0::{ty}, {minimum} - {minimum}, abs(NULL::{ty})')
            check(f'SELECT {minimum} * (-1)::{ty}', '22003')
            check(f'SELECT {maximum} * 2::{ty}', '22003')
            check(f'SELECT {minimum} - {one}', '22003')
            check(f'SELECT {maximum} - (-1)::{ty}', '22003')
            check(f'SELECT abs({minimum})', '22003')
            check(f'SELECT {one} << {8 * width - 1}, {minimum} >> 1, {one} << 1 + 2')
            check(f'SELECT {maximum} << 1, {minimum} >> 3::int2, {one} << NULL::int4')
            check(f"SELECT 2::{ty} * '3', '4' - 5::{ty}, NULL * 3::{ty}, 1::{ty} - NULL")
            for right in ('int2', 'int4', 'int8'):
                check(f'SELECT 5::{ty} * 3::{right}, 7::{ty} - 15::{right}, NULL::{ty} * 2::{right}')
        check('SELECT 32767::int2 * 2, (-32768)::int2 - 1, (-1::int2<<15)::text')
        check("SELECT abs('-2'), abs((-1.25)::float4), abs((-1.25)::float8), abs((-2.50)::numeric)")
        check('SELECT 1394::regproc,1395::regproc,1396::regproc,1397::regproc,1398::regproc,1705::regproc')
        check('CREATE TABLE vals (v int2)')
        check('INSERT INTO vals VALUES (0), (1234), (-1234), (32767), (-32767)')
        check('SELECT v, v * 2::int2 AS x FROM vals', '22003')
        check('SELECT v, v - 2::int2 AS x FROM vals', '22003')
        check('SELECT v, v * 2::int2 AS x FROM vals WHERE abs(v) < 16384')
        sql = 'SELECT abs($1::int2), $1 * $2::int4, $1 - $2, $1 << $3'
        record(sql, client.parse(sql) + client.describe('S'))
        record('bind', client.bind([struct.pack('!h', -20000), struct.pack('!i', 3),
                                    struct.pack('!i', 1)], formats=[1], results=[1]))
        record('execute', client.execute() + client.sync())
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-integer-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            server = Server(base / 'store', base)
            try:
                expected, actual = observe(pg.port), observe(server.port)
                for a, b in zip(expected, actual, strict=True):
                    assert a == b, (a, b)
                print(len(actual), 'arithmetic observations matched PostgreSQL')
                check_protocol(pg.port, server.port)
            finally:
                server.kill()
        finally:
            pg.kill()
