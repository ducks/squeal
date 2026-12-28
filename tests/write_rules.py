"""Check write suppression, rule persistence, rollback and COPY rewrite errors."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from storage import Server
from transaction_timeout_reference import reference


def observe(server, restart=None):
    results = []

    def check(sql, code=None):
        events = query(client, sql)
        assert error_code(events) == code, (sql, events)
        if code:
            results.append([e['fields']['M'] for e in events if e['tag'] == 'E'])
        else:
            results.append(frames(events))

    with closing(Client(server.port)) as client:
        check("CREATE TABLE archive(k text)")
        check("INSERT INTO archive VALUES ('keep')")
        check("CREATE RULE guard AS ON DELETE TO archive DO INSTEAD NOTHING")
    if restart:
        server.kill()
        server = restart()
    try:
        with closing(Client(server.port)) as client:
            check("DELETE FROM archive")
            check("COPY (SELECT * FROM archive) TO STDOUT")
            check("BEGIN")
            check("DROP RULE guard ON archive")
            check("DELETE FROM archive")
            check("ROLLBACK")
            check("COPY (DELETE FROM archive RETURNING k) TO STDOUT", "0A000")
            check("DROP RULE guard ON archive")
            for clause in ["DO ALSO DELETE FROM archive",
                           "DO INSTEAD (DELETE FROM archive; DELETE FROM archive)",
                           "WHERE new.k <> 'keep' DO INSTEAD DELETE FROM archive",
                           "DO INSTEAD NOTIFY changed"]:
                check("CREATE RULE redirect AS ON INSERT TO archive " + clause)
                check("COPY (INSERT INTO archive DEFAULT VALUES) TO STDOUT", "0A000")
                check("DROP RULE redirect ON archive")
            check("COPY (DELETE FROM archive RETURNING k) TO STDOUT")
    finally:
        server.kill()
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        expected = observe(reference(base))

        def start():
            return Server(base / 'store', base)

        actual = observe(start(), start)
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'write rule checks matched PostgreSQL across restart')
