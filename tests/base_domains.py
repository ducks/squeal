"""Compare base domains."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            details = [(e['fields']['M'], e['fields'].get('D'), e['fields']['S'], e['fields']['C']) for e in events if e['tag'] in ('E', 'N')]
            results.append((sql, rows(events), details))

        if not restart:
            check("CREATE TYPE label_data")
            check("CREATE FUNCTION label_input(cstring,oid,integer) RETURNS label_data LANGUAGE internal IMMUTABLE PARALLEL SAFE STRICT AS 'varcharin'")
            check("CREATE FUNCTION label_output(label_data) RETURNS cstring LANGUAGE internal IMMUTABLE PARALLEL SAFE STRICT AS 'varcharout'")
            check("CREATE TYPE label_data (input=label_input,output=label_output,alignment=integer,storage=main)")
            check("CREATE DOMAIN user_label AS label_data")
            check("SELECT typinput,typoutput,typstorage FROM pg_type WHERE typname='user_label'")
            check("ALTER TYPE label_data SET (storage=extended)")
            check("CREATE TABLE labels(v user_label)")
            check("INSERT INTO labels VALUES ('hi'),('β '),(''),(NULL)")
        check("SELECT typinput,typoutput,typreceive,typstorage,typalign,typlen FROM pg_type WHERE typname='user_label'")
        check("SELECT typinput,typoutput,typstorage FROM pg_type WHERE typname='_user_label'")
        check("TABLE labels")
        check("SELECT 'typed'::user_label::label_data::text")
        if restart:
            check("DROP TABLE labels")
            check("DROP DOMAIN user_label")
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1), ('preallocated', 1000)]:
            actual = []
            for restart in (False, True):
                server = Server(root / layout, root, layout=layout, checkpoint=checkpoint)
                try:
                    actual.extend(observe(server.port, restart))
                finally:
                    server.kill()
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            print(layout, len(actual), 'base_domains observations matched PostgreSQL')
