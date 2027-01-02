"""Check array/non-array binary coercions against the PostgreSQL regression module."""
from contextlib import closing
from pathlib import Path
import tempfile

from regress_module import MODULE
from search_path_reference import NamedClient
from storage import Server
from toast_catalog import execute
from transaction_timeout_reference import reference


def observe(port):
    with closing(NamedClient(port)) as client:
        execute(client, f"CREATE FUNCTION bc(oid,oid) RETURNS bool AS '{MODULE}', "
                "'binary_coercible' LANGUAGE C STRICT STABLE")
        execute(client, "CREATE TYPE pigment AS ENUM ('blue','red')")
        cases = {}
        for source in ('integer', 'integer[]', 'name[]', 'text', 'text[]', 'oidvector',
                       'int2vector', 'anyarray', 'pigment', 'pigment[]'):
            for target in ('anyarray', 'anynonarray', 'anycompatiblearray', 'anycompatiblenonarray'):
                cases[source, target] = execute(client,
                    f"SELECT bc('{source}'::regtype::oid,'{target}'::regtype::oid)")
        return cases


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base, extra=['--regress-module', str(MODULE)])
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for key, result in expected.items():
            assert result == actual[key], (key, result, actual[key])
        print(len(expected), 'binary coercions matched PostgreSQL')
