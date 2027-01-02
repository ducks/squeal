"""Compare conflict EXISTS against PostgreSQL."""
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
        def run(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            errors = [tuple(e['fields'].get(k) for k in ('C', 'M', 'P', 'H', 'D'))
                      for e in events if e['tag'] == 'E']
            results.append((sql, rows(events), errors, events[-1]['status'],
                            [e['command'] for e in events if e['tag'] == 'C']))

        run("CREATE TABLE entries(id int PRIMARY KEY, k int)")
        run("CREATE TABLE allowed(k int)")
        run("INSERT INTO entries VALUES (1,10)")
        run("INSERT INTO allowed VALUES(20),(20),(30),(NULL)")
        def probe(value, query):
            run(f"INSERT INTO entries AS dst VALUES(1,{value}) ON CONFLICT(id) DO UPDATE "
                f"SET k=excluded.k WHERE EXISTS ({query}) RETURNING *")

        lookup = "SELECT 1 FROM allowed a WHERE a.k=excluded.k"
        probe(99,lookup)
        probe(20,lookup)
        probe("NULL",lookup)
        probe(30, "SELECT 1 FROM allowed a WHERE a.k=excluded.k AND a.k<25")
        probe(30, "SELECT 1 FROM allowed a WHERE a.k=dst.k")
        run("BEGIN")
        probe(40, "SELECT 1 FROM entries e WHERE excluded.id=e.id")
        run("SELECT * FROM entries")
        run("ROLLBACK")
        run("SELECT * FROM entries")
        run("DELETE FROM allowed")
        plan = ("EXPLAIN (COSTS OFF) INSERT INTO entries AS dst VALUES(1,2) ON CONFLICT(id) "
                "DO UPDATE SET k=excluded.k WHERE EXISTS (SELECT 1 FROM allowed a WHERE a.k=excluded.k)")
        run(plan)
        run("CREATE UNIQUE INDEX first_allowed ON allowed(k)")
        run(plan)
        run("CREATE UNIQUE INDEX next_allowed ON allowed(k)")
        run(plan)
        run(plan.replace("a.k=excluded.k", "a.k=dst.id"))
        probe(20,lookup)
        run("SELECT * FROM entries")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-conflict-exists-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'store', base)
        try:
            actual = observe(db.port)
        finally:
            db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'INSERT conflict plan observations matched PostgreSQL')
