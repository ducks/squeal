"""Verify corruption-test exports through safe bytea round trips."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from regress_module import MODULE
from storage import Server
from transaction_timeout_reference import reference


def statements():
    for name, args, result, symbol in [
        ('raw', 'bytea', 'text', 'test_bytea_to_text'),
        ('payload', 'text', 'bytea', 'test_text_to_bytea'),
        ('width_at', 'text,text,text,int', 'int', 'test_mblen_func'),
    ]:
        yield f"CREATE FUNCTION {name}({args}) RETURNS {result} LANGUAGE C STRICT AS '{MODULE}', '{symbol}'"
    yield 'CREATE TABLE samples (id int, v text)'
    for i, data in enumerate(['', '6162', '610062', '61c3a9', '61c3', '61c30062', '61f09f98']):
        yield f"INSERT INTO samples VALUES ({i}, raw(decode('{data}', 'hex')))"
        for fn in ['payload(v)', 'length(v)', 'octet_length(v)', 'payload(reverse(v))',
                   'payload(substr(v,1,1))', 'payload(substr(v,2,1))']:
            yield f'SELECT {fn} FROM samples WHERE id = {i}'
    for fn in ['pg_mblen_unbounded', 'pg_mblen_cstr', 'pg_mblen_with_len', 'pg_mblen_range']:
        for row in [3, 4, 5]:
            yield f"SELECT width_at('{fn}', 'UTF8', v, 1) FROM samples WHERE id = {row}"
    yield "SELECT payload(raw('a') || raw(decode('0062','hex')))"
    yield "SELECT payload(regexp_replace(v, '^a(.)b$', '\\1')) FROM samples WHERE id = 5"
    yield "SELECT convert_to(substr(v, 2, 1), 'UTF8') FROM samples WHERE id = 5"
    for bad in ['80', 'c3', 'c3ff', 'e280', 'f09f']:
        yield f"SELECT ascii(raw(decode('{bad}', 'hex')))"
    yield 'SELECT raw(NULL), payload(NULL)'


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='raw-text-') as tmp:
        base = Path(tmp)
        after = ['SELECT id,payload(v) FROM samples ORDER BY id']
        pg = reference(base)
        try:
            expected = list(observe(pg.port, [*statements(), *after]))
        finally:
            pg.kill()
        actual = []
        for queries in (statements(), after):
            sq = Server(base / 'store', base, extra=['--regress-module', str(MODULE)])
            try:
                actual.extend(observe(sq.port, queries))
            finally:
                sq.kill()
        # Constant errors may precede RowDescription on the reference.
        def result(row):
            sql, fields, rows, tags, errors = row
            return sql, None if errors else fields, rows, tags, errors

        diff = [(a,b) for a,b in zip(expected, actual, strict=True) if result(a) != result(b)]
        assert not diff, diff
        print(len(actual), 'raw text comparisons matched PostgreSQL')
