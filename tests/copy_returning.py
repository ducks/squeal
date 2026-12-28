"""Check COPY writes and rollback on PostgreSQL's simple query protocol."""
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

        check("CREATE TABLE exports(id serial PRIMARY KEY, label text)")
        check("COPY (INSERT INTO exports(label) VALUES ('a'), (NULL) RETURNING id, label) TO STDOUT")
        check("COPY (UPDATE exports SET label = 'b,c' WHERE id = 1 RETURNING id, label) TO STDOUT CSV")
        check("COPY (DELETE FROM exports WHERE id = 99 RETURNING id) TO STDOUT")
        check("BEGIN")
        check("COPY (DELETE FROM exports WHERE id = 1 RETURNING id) TO STDOUT")
        check("ROLLBACK")
        for action in ["INSERT INTO exports DEFAULT VALUES", "DELETE FROM exports",
                       "UPDATE exports SET label = 'bad'"]:
            check(f"COPY ({action}) TO STDOUT", '0A000')
        check("COPY (INSERT INTO exports(label) VALUES ('c') RETURNING id) TO STDOUT")
        check("COPY (INSERT INTO exports(id) VALUES (4), (1) RETURNING id) TO STDOUT", '23505')
        check("COPY (SELECT * FROM exports ORDER BY id) TO STDOUT")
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
        print(len(actual), 'COPY write checks matched PostgreSQL')
