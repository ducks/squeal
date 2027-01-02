"""Check interpreted-server JIT threshold state and transaction scope."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            notices = [(e['fields']['C'], e['fields']['M']) for e in events if e['tag'] == 'N']
            records.append((sql, rows(events), notices, [e['command'] for e in events if e['tag'] == 'C']))

        check("SHOW jit_above_cost")
        check("SET jit_above_cost=0")
        check("SHOW jit_above_cost")
        check("SET jit_above_cost TO DEFAULT")
        check("SHOW jit_above_cost")
        check("SET jit_above_cost = '123.45678'")
        check("SHOW jit_above_cost")
        check("BEGIN")
        check("SET LOCAL jit_above_cost = -1")
        check("SHOW jit_above_cost")
        check("COMMIT")
        check("SHOW jit_above_cost")
        check("BEGIN")
        check("SET jit_above_cost = '1e8'")
        check("SHOW jit_above_cost")
        check("ROLLBACK")
        check("SHOW jit_above_cost")
        for bad in ["-2", "'NaN'", "'bogus'"]:
            check(f"SET jit_above_cost = {bad}", "22023")
        check("SHOW jit_above_cost")
        check("RESET jit_above_cost")
        check("SHOW jit_above_cost")
    return records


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
        print(len(actual), "JIT cost observations matched PostgreSQL")
