"""Check float math on PostgreSQL's simple query protocol."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            if code:
                results.append((code, events[-1]['status']))
            else:
                results.append(frames(events))

        check("SELECT power(2::float8,3::float8),power('NaN'::float8,0::float8)")
        check("SELECT power('-Infinity'::float8,3.5::float8)", "2201F")
        check("SELECT power(0::float8,-1::float8)", "2201F")
        check("SELECT ceil(0.5::float8), ceiling(-3.9::float8), round(2.5::float8), sign('NaN'::float8)")
        check("SELECT sqrt(64::float8), exp(0::float8), ln(1::float8)")
        check("SELECT ln(0::float8)", "2201E")
        check("SELECT exp(1000::float8)", "22003")
        check("SELECT exp(-1000::float8)", "22003")
        check("SELECT sinh(1::float8),cosh(1::float8),tanh(1::float8)")
        check("SELECT asinh(1::float8),acosh(2::float8),atanh(0.5::float8)")
        check("SELECT acosh(0::float8)", "22003")
        check("SELECT trunc(-2.6::float8), |/ 64::float8, ||/ 27::float8")
        check("SET extra_float_digits = -1")
        check("SELECT erf(2::float8),erfc(2::float8),gamma(5::float8),lgamma(3::float8)")
        check("SELECT gamma(-1::float8)", "22003")
        check("SELECT gamma(-1000.5::float8)", "22003")
        check("SELECT sind(30),cosd(60),tand(45),cotd(180),tand(270)")
        check("SELECT asind(0.5::float8),acosd(-0.5::float8),atand(1),atan2d(1,0)")
        check("SELECT float8send(1::float8),float8send('-0'::float8)")
        check("SELECT gamma(NULL::float8),sqrt(NULL::float8)")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / 'store', root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'float math checks matched PostgreSQL')
