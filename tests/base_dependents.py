"""Compare base dependents."""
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
            check("CREATE FUNCTION label_send(label_data) RETURNS bytea LANGUAGE internal STABLE PARALLEL SAFE STRICT AS 'varcharsend'")
            check("CREATE FUNCTION label_recv(internal,oid,integer) RETURNS label_data LANGUAGE internal STABLE PARALLEL SAFE STRICT AS 'varcharrecv'")
            check("CREATE DOMAIN user_label AS label_data")
            check("ALTER TYPE label_data SET (send=label_send, receive=label_recv)")
        check("DROP FUNCTION label_send(label_data)", "2BP01")
        check("DROP TYPE label_data", "2BP01")
        if restart:
            check("DROP TYPE label_data CASCADE")
            check("SELECT typname FROM pg_type WHERE typname IN ('user_label','label_data','_user_label','_label_data')")
            check("SELECT proname FROM pg_proc WHERE proname IN ('label_send','label_recv','label_input','label_output')")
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
            print(layout, len(actual), 'base_dependents observations matched PostgreSQL')
