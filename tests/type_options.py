"""Compare base type option errors including quoted names and warning positions."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    observations = []
    with closing(NamedClient(port)) as client:
        def check(statement):
            events = query(client, statement)
            observations.append((statement, error_code(events),
                [{k: event['fields'].get(k) for k in ('M','S','C','P','H')}
                 for event in events if event['tag'] in ('E','N')]))

        check("CREATE TYPE sample")
        check('CREATE TYPE sample ("Input"=unknown_in, "Output"=unknown_out, "Passedbyvalue")')
        check('CREATE TYPE sample (INPUT=anything, "output-name"=unknown_out)')
        check("CREATE TYPE sample (INPUT=array_in, OUTPUT=array_out, ELEMENT=integer, INTERNALLENGTH=40)")
        check("DROP TYPE sample")
        check("CREATE TYPE sample (INPUT=array_in, OUTPUT=array_out, ELEMENT=int, INTERNALLENGTH=32)")
    return observations


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(root / 'native', root)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'base type diagnostics matched PostgreSQL')
