"""Compare type support."""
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
            check("BEGIN")
            check("ALTER TYPE label_data SET (send=label_send,storage=extended)")
            check("SELECT typsend,typstorage FROM pg_type WHERE typname='user_label'")
            check("ROLLBACK")
            check("SELECT typsend,typstorage FROM pg_type WHERE typname='user_label'")
            check("ALTER TYPE label_data SET (receive=label_recv,send=label_send)")
            check("ALTER TYPE label_data SET (typmod_in=varchartypmodin,typmod_out=varchartypmodout,analyze=ts_typanalyze,subscript=raw_array_subscript_handler)")
        for name in ("label_data","_label_data","user_label","_user_label"):
            check(f"SELECT typinput,typoutput,typreceive,typsend,typmodin,typmodout,typanalyze,typsubscript,typstorage FROM pg_type WHERE typname='{name}'")
        check("SELECT label_send('example'::label_data)")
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
            print(layout, len(actual), 'type_support observations matched PostgreSQL')
