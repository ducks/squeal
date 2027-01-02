"""Compare varchar lower."""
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
            check("ALTER TYPE label_data SET (typmod_in=varchartypmodin, typmod_out=varchartypmodout)")
            check("CREATE FUNCTION lower_label(label_data(2)) RETURNS label_data(1) LANGUAGE internal STRICT IMMUTABLE AS 'lower'")
            check("CREATE FUNCTION text_lower(text) RETURNS label_data(1) LANGUAGE internal STRICT IMMUTABLE AS 'lower'")
            check("CREATE TABLE labels(v label_data)")
            check("INSERT INTO labels VALUES ('ABCDEFG'), ('βB'), (NULL)")
        check("SELECT lower_label(v) FROM labels", "42P22")
        check("SELECT lower_label(NULL::label_data)")
        check("SELECT text_lower('EXAMPLE')")
        check("SELECT lower_label('MIXED input'::label_data)", "42P22")
        if restart:
            check("DROP FUNCTION lower_label(label_data)")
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
            print(layout, len(actual), 'varchar_lower observations matched PostgreSQL')
