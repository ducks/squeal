"""Compare lexical boundaries, Unicode decoding and raw scanner diagnostics."""
from contextlib import closing
from pathlib import Path
import re
import tempfile

from copy_cases import query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def statements():
    path = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql'
    prefix = path.read_text().split('SET standard_conforming_strings TO off;')[0]
    upstream = re.findall(r'^(?:SELECT|SET).*?;', prefix, re.M | re.S)
    assert len(upstream) == 28, len(upstream)
    yield from upstream
    yield "SELECT 'a' -- 'discard me'\r\n -- another\n'b''c'\t\n''\r'd'"
    yield "SELECT 'a'\v\r\f'b', 'c' -- \r'd'"
    yield "SELECT B'01'\n'11', X'f'\n'0'"
    yield "SELECT 'a'\n'\\n', E'a'\n'\\n'"
    yield "SELECT E'\\xe3' -- utf8\n'\\x81'\n'\\x82'"
    yield "SELECT U&'!D83D'\n'!DE00!!' /* gap */ UESCAPE '!'"
    yield "SELECT U&'!+01'\n'F600' uescape $$!$$"
    yield r"""SELECT U&'a!!b' UESCAPE E'\x21' AS U&"!!a""b" UESCAPE '!'"""
    yield r"""SELECT 1 AS U&"\00E9\+01F600" """
    yield r"""SELECT U&"A#0042" UESCAPE '#' FROM (SELECT 2 AS "AB") AS a"""
    yield "SELECT 'a' 'b'"
    yield "SELECT 'a' /*\n*/ 'b'"
    yield "SELECT $$a$$\n'b'"
    yield "SELECT 'a'\nE'b'"
    yield "SELECT 'x' AS \"a\"\n\"b\""
    yield "SELECT 'a'\n'unclosed"
    yield "SELECT U&'a'\n'unclosed"
    yield 'SELECT 1 AS U&"unclosed'
    yield 'SELECT 1 AS U&""'
    yield 'SELECT 1 AS ""'
    yield "SELECT U&'x' UESCAPE"
    yield "SELECT U&'x' UESCAPE U&'!'"
    for escape in ["''", "'ff'", "'a'", "'0'", "' '", "'é'", "'\"'", "''''", "E'\\n'"]:
        yield f"SELECT U&'x' UESCAPE {escape}"
    yield "SELECT U&'a!123' UESCAPE '!'"
    yield r"""SELECT 1 AS U&"invalid\+110000" """
    yield "SELECT 'a;'\n'b'; SELECT U&'\\00E9' AS U&\"\\0041\""


def observe(port):
    results = []
    with closing(Client(port)) as client:
        def record(sql, events):
            columns = [(c['name'], c['oid'], c['modifier'])
                       for event in events if event['tag'] == 'T' for c in event['columns']]
            errors = [tuple(e['fields'].get(k) for k in 'CMDHP')
                      for e in events if e['tag'] == 'E']
            results.append((sql, columns, rows(events), errors))

        for sql in statements():
            record(sql, query(client, sql))
        sql = "SELECT U&'!0061'\n'!!' UESCAPE '!' AS U&\"\\0041\", E'x'\n'\\t'"
        record(sql, client.parse(sql) + client.describe('S') + client.bind([])
               + client.execute() + client.sync())
        sql = "SELECT U&'!0061'\n'!!' UESCAPE '0'"
        record(sql, client.parse(sql) + client.sync())
    return results


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-continuation-') as tmp:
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
        print(len(actual), 'literal and identifier observations matched PostgreSQL')
