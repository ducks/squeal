"""Compare session string modes and lexical warnings with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql'
    source = path.read_text()
    first = source[source.index('SET standard_conforming_strings TO off;'):source.index('-- bytea')]
    second = source[source.index('-- test behavior of escape_string_warning'):source.index('-- Additional string functions')]
    upstream = re.findall(r'^(?:SELECT|SET|RESET|SHOW).*?;', first + second, re.M | re.S | re.I)
    assert len(upstream) == 26, len(upstream)
    yield from upstream
    yield 'RESET escape_string_warning'
    yield 'BEGIN'
    yield 'SET LOCAL standard_conforming_strings = f'
    yield r"SELECT '\t\n', 'quote\'', 'slash\\', '\u00E4', '\303\244', '\xC3\xA4'"
    yield r"""SELECT E'\n', $$\n$$, B'01', X'2f', 1 AS U&"\0041" """
    yield "SELECT 'x' -- trivia\n'\\t', 'café\\r', 'a\\'b;c'"
    yield "SET LOCAL escape_string_warning = false"
    yield r"SELECT '\t', E'\r'"
    yield 'ROLLBACK'
    yield r"SELECT '\t', E'\r'"
    yield r"SET standard_conforming_strings = off; SELECT 'a\nb'"
    yield r"SET standard_conforming_strings = on; SELECT 'a\nb'"
    yield r"SELECT 'a\nb'"
    yield "SET standard_conforming_strings = invalid"
    yield "SET escape_string_warning = invalid"
    yield "SELECT set_config('standard_conforming_strings', 'off', false)"
    yield r"SELECT '\000'"
    yield r"SELECT '\u123'"
    yield r"SELECT '\u0000'"
    yield r"SELECT 'a\'"
    yield 'SET client_min_messages = error'
    yield r"SELECT 'a\n'"
    yield 'RESET client_min_messages'
    yield r"SET escape_string_warning = off; SELECT 'a\n'"
    yield r"SET escape_string_warning = on; SELECT 'a\n'"
    yield r"SELECT 'a\t' -- the comment contains a slash \ " + "\n'\\r'"
    yield r"SELECT 'a\';b'; SELECT 'c\\d'"
    yield "CREATE TABLE words (v text)"
    yield r"INSERT INTO words VALUES ('quote\'; semi'), ('abc\\')"
    yield 'SELECT * FROM words ORDER BY v'
    yield r"PREPARE legacy_plan AS SELECT '\t'"
    yield 'RESET standard_conforming_strings'
    yield 'EXECUTE legacy_plan'
    yield 'DEALLOCATE legacy_plan'
    yield 'SET standard_conforming_strings = off'


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events):
            columns = [(c['name'], c['oid']) for e in events
                       if e['tag'] == 'T' for c in e['columns']]
            diagnostics = [(e['tag'], tuple(e['fields'].get(k) for k in 'SCMDHP'))
                           for e in events if e['tag'] in ('N', 'E')]
            status = [bytes.fromhex(e['body_hex']) for e in events if e['tag'] == 'S'
                      and bytes.fromhex(e['body_hex']).startswith(
                          (b'standard_conforming_strings\0', b'escape_string_warning\0'))]
            results.append((sql, columns, rows(events), diagnostics, status))

        for sql in statements():
            record(sql, query(client, sql))
        sql = r"SELECT 'a\t', $1::text"
        record(sql, client.named_parse(sql, 'legacy') + client.sync())
        for sql in ['RESET standard_conforming_strings', "SET search_path = ''"]:
            record(sql, query(client, sql))
        record('bind', client.named_bind('legacy', values=[br'\t']))
        record('execute', client.named_execute() + client.sync())
        sql = 'SET standard_conforming_strings = off'
        record(sql, query(client, sql))
        sql = r"SELECT '\t', U&'\0041'"
        record(sql, client.parse(sql) + client.sync())
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-legacy-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        diff = [(a, b) for a, b in zip(expected, actual, strict=True) if a != b]
        for pair in diff:
            print(pair)
        assert not diff, len(diff)
        print(len(actual), 'legacy string observations matched PostgreSQL')
