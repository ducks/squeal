"""Compare box corner reads and nested coordinates."""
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

        check("CREATE TABLE regions (id integer, area box)")
        check("INSERT INTO regions VALUES (1,'(2,5),(9,4)'),(2,'(3,1),(-1,-2)'),(3,NULL)")
        for index in ["0","1","-1","2","NULL","1::int2"]:
            check(f"SELECT id,area[{index}],(area[{index}])[0],(area[{index}])[1] FROM regions ORDER BY id")
        check("SELECT area FROM regions ORDER BY (area[0])[0]")
        check("SELECT id FROM regions WHERE (area[1])[1] < 0")
        check("SELECT (box '((1,3),(2,4))')[0]")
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
        print(len(actual), "box subscript observations matched PostgreSQL")
