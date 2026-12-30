"""Probe type namespace, physical size, array identity and search path visibility."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, inventory=None):
    results = []
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events[:3])
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events)))

        if inventory is None:
            inventory = rows(query(client, 'SELECT oid FROM pg_type WHERE oid < 16384 ORDER BY oid'))
            assert len(inventory) >= 140
        for i in range(0, len(inventory), 32):
            ids = ','.join(row[0] for row in inventory[i:i+32])
            check('SELECT oid, typnamespace, typlen, typarray, pg_type_is_visible(oid) '
                  f'FROM pg_catalog.pg_type WHERE oid IN ({ids}) ORDER BY oid')
        check("SELECT pg_type_is_visible(0), pg_type_is_visible(NULL), "
              "pg_catalog.pg_type_is_visible('int4'::regtype), pg_type_is_visible(99999999::oid)")
        check("CREATE TYPE mood_probe AS ENUM ('yes', 'no')")
        check("CREATE TYPE pair_probe AS (x int, y int)")
        check("CREATE DOMAIN id_probe AS int")
        check("CREATE TYPE span_probe AS RANGE (subtype=int, multirange_type_name=zones_probe)")
        check("CREATE TYPE hidden_probe AS RANGE (subtype=int, multirange_type_name=int4)")
        check("SELECT t.typname,a.typname FROM pg_type t JOIN pg_type a ON t.typarray=a.oid "
              "WHERE t.typname IN ('mood_probe','id_probe') ORDER BY t.typname")
        lookup = """SELECT t.typname,n.nspname,t.typlen,t.typrelid <> 0,
                           pg_catalog.pg_type_is_visible(t.oid)
                    FROM pg_catalog.pg_type t
                    LEFT JOIN pg_catalog.pg_namespace n ON n.oid=t.typnamespace
                    WHERE t.typname IN ('mood_probe','_mood_probe','pair_probe','id_probe',
                        'span_probe','zones_probe','int4','character_data')
                    ORDER BY 1,2"""
        check("CREATE TYPE character_data AS ENUM ('probe')")
        for path in ['public', "''", 'information_schema, public',
                     'information_schema', 'public, information_schema', 'public']:
            check(f'SET search_path = {path}')
            check(lookup)
            check("SELECT pg_catalog.format_type(t.oid,NULL) FROM pg_type t "
                  "WHERE t.typname IN ('span_probe','zones_probe') ORDER BY t.typname")
        check("SELECT format_type(oid, NULL) FROM pg_type WHERE typname='int4' AND typnamespace=2200")
        oid = rows(query(client, "SELECT oid FROM pg_type WHERE typname='zones_probe'"))[0][0]
        check("DROP TYPE span_probe")
        events = query(client, f'SELECT pg_type_is_visible({oid}::oid)')
        assert rows(events) == [[None]], events
    return inventory, results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-type-visibility-') as temp:
        base = Path(temp)
        server = Server(base / 'native', base)
        try:
            inventory, actual = observe(server.port)
        finally:
            server.kill()
        pg = reference(base)
        try:
            _, expected = observe(pg.port, inventory)
        finally:
            pg.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left[:2] == right[:2], (left[:2], right[:2])
            if left[2] != right[2]:
                print(left[0], [(a,b) for a,b in zip(left[2],right[2]) if a != b][:8],
                      len(left[2]), len(right[2]))
        assert expected == actual
        print(len(expected), 'type visibility observations matched PostgreSQL for', len(inventory), 'types')
