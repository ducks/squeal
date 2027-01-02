"""Compare the reverse_name export against PostgreSQL's regression module."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference

MODULE = ROOT / '.cache/reference/build/src/test/regress/regress.so'


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            results.append((sql, rows(events), code))

        check(f"CREATE FUNCTION reverse_name(name) RETURNS name AS '{MODULE}' LANGUAGE C STRICT")
        check(f"CREATE FUNCTION invert(name) RETURNS name AS '{MODULE}', 'reverse_name' LANGUAGE C STRICT")
        check("SELECT reverse_name('abcdef'::name),invert('alpha'),reverse_name(NULL::name)")
        check("SELECT reverse_name(''),invert('" + 'ab' * 40 + "')")
        check("CREATE TABLE labels(id int, tag name)")
        check("INSERT INTO labels VALUES (1,'apple'),(2,NULL),(3,'banana')")
        check("UPDATE labels SET tag=reverse_name(tag)")
        check("SELECT id,tag FROM labels ORDER BY id")
        check("DROP FUNCTION invert(name)")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-regress-module-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base, extra=['--regress-module', str(MODULE)])
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'name reversal observations matched PostgreSQL')


if __name__ == '__main__':
    main()
