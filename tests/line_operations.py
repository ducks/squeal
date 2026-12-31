"""Check line predicates, mixed distances, nulls and errors against PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


OVERFLOW = "SELECT line '{1e308,1,0}' ?-| line '{1e308,1,0}'"


def statements():
    yield "CREATE TABLE rays (l line)"
    yield ("INSERT INTO rays VALUES ('{3,4,1}'), ('{1,0,-2}'), ('{0,2,9}'), "
           "('{1,-1,4}'), ('{1,2,NaN}'), ('{NaN,NaN,NaN}'), (NULL)")
    yield "SELECT ?| l, ?- l, isvertical(l), ishorizontal(l), line_vertical(l), line_horizontal(l) FROM rays"
    for value in ["{1,0,-1}", "{0,-1,4}", "{-6,-8,4}", "{4,-3,8}", "{NaN,0,1}",
                  "{1,0.0000001,1}", "{1,1,0}", "{5,2,1}", "{1,1,Infinity}"]:
        arg = f"line '{value}'"
        for op, name in [("?||", "line_parallel"), ("?-|", "line_perp"), ("?#", "line_intersect"),
                         ("#", "line_interpt"), ("<->", "line_distance")]:
            yield f"SELECT l {op} {arg}, {arg} {op} l, {name}(l,{arg}) FROM rays"
        yield f"SELECT isparallel(l,{arg}), isperp(l,{arg}) FROM rays"
    for value in ["(1,1),(2,2)", "(1,0),(1,0)", "(2,3),(2,-4)", "(1,2),(4,2)", "(0,0),(1,NaN)"]:
        seg = f"lseg '{value}'"
        yield f"SELECT l ## {seg}, close_ls(l,{seg}) FROM rays"
        yield f"SELECT l <-> {seg}, {seg} <-> l, dist_ls(l,{seg}), dist_sl({seg},l) FROM rays"
        yield f"SELECT {seg} <@ l, {seg} ?# l, on_sl({seg},l), inter_sl({seg},l) FROM rays"
        yield f"SELECT l ?# box '{value}', inter_lb(l,box '{value}') FROM rays"
    yield "SELECT line '{1,1,0}' # '{1,1,1}', '{1,1,0}' ?|| line '{1,1,1}'"
    yield "SELECT NULL::line ?# NULL::box, NULL::line ## NULL::lseg"
    yield "INSERT INTO rays VALUES ('{1e308,1,0}')"
    yield "SELECT l ?-| l FROM rays"
    yield OVERFLOW


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        for sql in statements():
            events = query(client, sql)
            code = error_code(events)
            errors = [e['fields']['M'] for e in events if e['tag'] == 'E']
            assert not code or code in ("22003","22012"), (sql, events)
            columns = [(col["name"], col["oid"]) for e in events if e["tag"] == "T"
                       for col in e["columns"]]
            results.append((sql, columns, rows(events), code, errors))
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-geometry-') as tmp:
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
        # The constant fails during planning in PostgreSQL and at execution
        # in Squeal. Check the diagnostic and track this protocol gap separately.
        pg_constant, sq_constant = expected.pop(), actual.pop()
        for sql, _, result, code, errors in [pg_constant, sq_constant]:
            assert (sql, result, code, errors) == (OVERFLOW, [], "22003", ["value out of range: overflow"])
        assert not pg_constant[1]
        if sq_constant[1]:
            assert sq_constant[1] == [('?column?', 16)]
            print("Known constant overflow gap, Squeal emits RowDescription before the error")
        diff = [(x, y) for x, y in zip(expected, actual, strict=True) if x != y]
        assert not diff, (len(diff), diff[:5])
        print(len(actual), 'line observations matched PostgreSQL')
