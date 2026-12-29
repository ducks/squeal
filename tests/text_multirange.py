"""Compare the multirangetypes input, constructor and cast block with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(Client(port)) as client:
        def check(sql):
            events = query(client, sql)
            errors = [tuple(e['fields'].get(k) for k in 'CMDP') for e in events if e['tag'] == 'E']
            labels = [[column['name'] for column in e['columns']] for e in events if e['tag'] == 'T']
            results.append((sql, rows(events), labels if not errors else [], errors))

        if not restart:
            check('CREATE TYPE textrange AS RANGE (subtype=text,collation="C")')
            path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/multirangetypes.sql'
            block = path.read_text().split('-- test unnest(multirange) function')[0]
            statements = [line for line in block.splitlines() if line.startswith('select ')]
            assert len(statements) == 64
            for sql in statements:
                check(sql)
            check('BEGIN')
            check('CREATE TYPE span AS RANGE (subtype=text,collation="C")')
            check("CREATE TYPE after_span AS ENUM ('ok')")
            check('COMMIT')
        check('SELECT typname,typtype FROM pg_type WHERE typname IN '
              "('span','span_multirange','textrange','textmultirange','after_span') ORDER BY typname")
        check("SELECT public.span_multirange(span('c','z'),span('a','c'))")
        check("SELECT textmultirange(NULL::textrange), NULL::textrange::textmultirange")
        check("SELECT textmultirange(NULL::textrange,textrange('a','c'))")
        check("SELECT textmultirange('{[b,c),[a,b)}')")
        check(r"""SELECT '{["]",z),[!,\))}'::public.textmultirange""")
        check("SELECT textmultirange '{[Ä,Ω]}'")
        check("SELECT 'textmultirange'::regtype")
        check("CREATE TYPE span_multirange AS ENUM ('x')")
        oid = int(rows(query(client, "SELECT oid FROM pg_type WHERE typname='span_multirange'"))[0][0])
        events = client.parse("SELECT $1", [oid]) + client.describe('S')
        events += client.bind([b'{[a,b),[b,c)}'], [0], [1]) + client.execute()
        assert next(e['columns'][0]['oid'] for e in events if e['tag'] == 'T') == oid
        binary = next((e['value_hex'][0] for e in events if e['tag'] == 'D'), None)
        assert binary, events
        results.append(('binary', binary))
        client.sync()
        if restart:
            check('DROP TYPE span')
            check("SELECT typname FROM pg_type WHERE typname IN ('span','span_multirange')")
            check("CREATE TYPE span_multirange AS ENUM ('x')")
            check('CREATE TYPE span AS RANGE (subtype=text,collation="C")')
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
            bad = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
            assert not bad, bad
            print(layout, len(actual), 'multirange observations matched PostgreSQL')
