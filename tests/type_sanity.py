"""Compare type metadata and sanity checks with the pinned PostgreSQL server."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference
from type_metadata import FIELDS, SUPPORT, TARGET


def pinned():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/type_sanity.sql'
    text = source.read_text()
    # The remaining correlation and three-way join gaps are
    # documented separately. This slice covers type, class and range metadata.
    for match in re.finditer(r'^SELECT\b[^;]*;', text, re.M):
        line = text.count('\n', 0, match.start()) + 1
        if (line <= 394 or 452 <= line <= 490) and line not in (63, 208):
            yield line, match[0]


def get(client, sql):
    events = query(client, sql)
    errors = [e['fields']['M'] for e in events if e['tag'] == 'E']
    fields = [(c['name'], c['oid'], c['modifier']) for event in events
              if event['tag'] == 'T' for c in event['columns']]
    return fields, rows(events), errors


def statements(types, procs):
    for ids, relation, fields in [(types, 'pg_type', FIELDS), (procs, 'pg_proc', SUPPORT)]:
        for i in range(0, len(ids), 40):
            batch = ','.join(ids[i:i+40])
            yield relation, f'SELECT oid,{fields} FROM {relation} WHERE oid IN ({batch}) ORDER BY oid'
    yield "pseudo", ("SELECT oid,typname,typinput,typoutput,typreceive,typsend,typlen,typelem,typarray "
                     "FROM pg_type WHERE typtype='p' ORDER BY oid")
    yield "pseudo", ("""SELECT '"any"'::regtype,'pg_catalog."any"'::regtype::oid,'anynonarray'::regtype,
                        'anycompatiblenonarray'::regtype,'record[]'::regtype,'shell_in(cstring)'::regprocedure""")
    yield "membership", ("SELECT 23::oid IN ('int4'::regtype,'text'::regtype), "
                         "'text'::regtype NOT IN (23::oid,NULL::oid), 23::oid IN ('int4'::regtype)")
    source = ROOT / ".cache/reference/postgresql-18.7/src/test/regress/sql/opr_sanity.sql"
    lines = source.read_text().splitlines()
    for line in (219, 229, 246, 256, 268):
        sql = "\n".join(lines[line - 1:]).split(";", 1)[0]
        assert sql.startswith("SELECT p1.oid"), (line, sql)
        yield f"procedure {line}", sql
    yield 'range', 'SELECT rngtypid,rngcanonical,rngmultitypid FROM pg_range ORDER BY rngtypid'
    yield 'bootstrap', ("SELECT t.oid,t.typname,c.oid,c.relname,c.reltype,a.oid,a.typname "
                        "FROM pg_type t JOIN pg_class c ON c.oid=t.typrelid "
                        "JOIN pg_type a ON a.oid=t.typarray "
                        "WHERE c.oid IN (1247,1249,1255,1259) ORDER BY t.oid")
    yield 'internal', ("SELECT oid,typname FROM pg_type WHERE typtype='b' AND "
                       "typarray=0 AND typelem=0 ORDER BY oid")
    yield 'multi', ("SELECT r.rngtypid,t.typname,a.typname FROM pg_range r "
                    "JOIN pg_type t ON r.rngmultitypid=t.oid JOIN pg_type a ON t.typarray=a.oid "
                    "ORDER BY r.rngtypid")
    yield 'aliases', ("SELECT 'pg_class'::regtype,'pg_type[]'::regtype,'pg_catalog._pg_proc'::regtype,"
                      "'regtype[]'::regtype,'pg_dependencies'::regtype,'pg_node_tree'::regtype,"
                      "'pg_brin_minmax_multi_summary'::regtype,'gtsvector'::regtype,'xml'::regtype")
    yield 'enum', "CREATE TYPE mood AS ENUM ('a','b')"
    yield 'domain', "CREATE DOMAIN number_d AS int4"
    yield 'domain', "CREATE DOMAIN mood_d AS mood CHECK (VALUE IN ('a','b'))"
    yield 'range', "CREATE TYPE rating AS RANGE (subtype = int4)"
    yield from pinned()
    yield 'composite', "CREATE TYPE coords AS (x int, y int)"
    yield 'custom', (f"SELECT typname,{FIELDS} FROM pg_type "
                     "WHERE typname IN ('mood','number_d','mood_d','rating','rating_multirange','coords','_coords','_rating_multirange','_mood','_number_d') ORDER BY typname")
    yield 'custom', ("SELECT t.typname,m.typname,r.rngcanonical FROM pg_range r "
                     "JOIN pg_type t ON r.rngtypid=t.oid JOIN pg_type m ON m.oid=r.rngmultitypid "
                     "WHERE t.typname='rating'")
    yield 'custom', ("SELECT t.typname,t.oid=c.reltype FROM pg_type t "
                     "JOIN pg_class c ON c.oid=t.typrelid WHERE t.typname='coords'")


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-type-sanity-') as tmp:
        base = Path(tmp)
        native = Server(base / 'native', base)
        try:
            with closing(NamedClient(native.port)) as sq:
                types = [r[0] for r in get(sq, 'SELECT oid FROM pg_type ORDER BY oid')[1]]
                procs = re.findall(r'Routine\((\d+),', TARGET.read_text())
                assert len(types) == len(set(types)) >= 181
                assert len(procs) == len(set(procs)) >= 295
                pg = reference(base)
                try:
                    with closing(NamedClient(pg.port)) as ref:
                        checks = list(statements(types, procs))
                        assert sum(isinstance(line, int) for line, _ in checks) == 53
                        for line, sql in checks:
                            expected = get(ref, sql)
                            actual = get(sq, sql)
                            assert not expected[2] and expected == actual, (line, sql, expected, actual)
                        for call in ("shell_in('x')", "anynonarray_in('x')", "internal_in('x')"):
                            assert get(sq, f"SELECT {call}")[2], call
                        print(len(checks), 'comparisons matched PostgreSQL across',
                              len(types), 'types and', len(procs), 'support routines')
                finally:
                    pg.kill()
        finally:
            native.kill()


if __name__ == '__main__':
    main()
