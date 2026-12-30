"""Bounded PL/pgSQL statements with row-local variables and formatted notices."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference
from wide_characters import definitions, MODULE


def statements():
    yield from definitions()
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/encoding.sql'
    text = source.read_text()
    yield text[text.index('CREATE FUNCTION test_encoding('):text.index('$$;') + 3]
    yield """CREATE FUNCTION classify(i int, label text) RETURNS void LANGUAGE plpgsql AS $$
        DECLARE answer text; n int;
        BEGIN
            n := i + 1;
            IF n < 0 THEN answer := 'negative';
            ELSIF n = 0 THEN answer = 'zero';
            ELSE
                IF n IS NULL THEN answer := 'missing'; ELSE answer := 'positive'; END IF;
            END IF;
            RAISE NOTICE '%% % % %', label, answer, n;
        END;
        $$;"""


def calls():
    for value in ['-4', '-1', '0', '900', 'NULL']:
        yield f"SELECT classify({value}, 'integer')"
    yield 'SELECT COUNT(test_encoding(encoding, description, input)) > 0 FROM encoding_tests'
    yield "SELECT test_encoding('SJIS','client only', 'abc')"


def observe(port, queries):
    with closing(NamedClient(port)) as client:
        for sql in queries:
            events = query(client, sql)
            assert not error_code(events), (sql, events[:3])
            notices = [e['fields']['M'] for e in events if e['tag'] == 'N']
            yield sql, rows(events), notices


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='scalar-blocks-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port, [*statements(), *calls(), *calls()]))
            assert len(expected[-2][-1]) == 56
        finally:
            pg.kill()
        actual = []
        for queries in ([*statements(), *calls()], calls()):
            sq = Server(root / 'native', root, extra=['--regress-module', str(MODULE)])
            try:
                actual.extend(observe(sq.port, queries))
            finally:
                sq.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'scalar block statements matched PostgreSQL before and after restart')
