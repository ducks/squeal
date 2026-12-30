"""PostgreSQL comparisons for regtype_arrays."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield "CREATE TABLE identifiers (types regtype[])"
    yield "INSERT INTO identifiers VALUES (ARRAY['integer', 'numeric']::regtype[])"
    yield "SELECT types FROM identifiers"
    yield from [
        "SELECT ARRAY['int4','text',NULL]::regtype[]",
        "SELECT '{int4,text}'::regtype[]",
        "SELECT 23::oid = ANY(ARRAY['int4','text']::regtype[])",
        "SELECT 25::oid != ALL(ARRAY['int4','text']::regtype[])",
        "SELECT 20::oid != ALL(ARRAY['int4',NULL]::regtype[])",
        "SELECT 23::oid != ALL('{}'::regtype[])",
        "SELECT ARRAY['int4'::regtype,'name'::regtype]",
        "SELECT ARRAY['missing_type']::regtype[]"
    ]


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='regtype_arrays-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port, statements()))
            assert [r[-1][0][0] for r in expected if r[-1]] == ["42704"]
        finally:
            pg.kill()
        sq = Server(root / 'native', root)
        try:
            actual = list(observe(sq.port, statements()))
        finally:
            sq.kill()
        differences = [(a,b) for a,b in zip(expected, actual, strict=True) if a != b]
        assert not differences, differences
        print(len(actual), 'regtype_arrays checks matched PostgreSQL')
