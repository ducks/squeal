"""PostgreSQL comparisons for aclitem_input."""
from pathlib import Path
import tempfile

from range_polymorphism import observe
from storage import Server
from transaction_timeout_reference import reference


def statements():
    yield from [
        "CREATE ROLE acl_reader",
        "CREATE ROLE acl_writer",
        "SET ROLE acl_reader",
        "SELECT USER, CURRENT_USER, CURRENT_ROLE",
        "RESET ROLE",
        "SELECT 'acl_reader=CU/acl_writer'::aclitem",
        "SELECT '=r/acl_writer'::aclitem",
        "SELECT 'acl_reader=rr*d/acl_writer'::aclitem",
        "SELECT NULL::aclitem",
        "CREATE TABLE saved_acl AS SELECT format('%I=UC/%I', 'acl_reader','acl_writer')::aclitem AS rights",
        "SELECT rights FROM saved_acl",
        "SELECT atttypid,attlen,attbyval,attalign,attstorage FROM pg_attribute WHERE attrelid='saved_acl'::regclass AND attnum=1",
        "SELECT typname,typinput,typelem,typarray FROM pg_type WHERE oid IN (1033,1034) ORDER BY oid",
        "SELECT format('%I=UC/%I', USER, USER)::aclitem::text = format('%I=UC/%I', USER, USER)",
        "SELECT 'acl_reader=q/acl_writer'::text::aclitem",
        "SELECT 'no_acl_role=r/acl_writer'::text::aclitem"
    ]


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='aclitem_input-') as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = list(observe(pg.port, statements()))
            assert [r[-1][0][0] for r in expected if r[-1]] == ["22P02","42704"]
        finally:
            pg.kill()
        sq = Server(root / 'native', root)
        try:
            actual = list(observe(sq.port, statements()))
        finally:
            sq.kill()
        differences = [(a,b) for a,b in zip(expected, actual, strict=True) if a != b]
        assert not differences, differences
        print(len(actual), 'aclitem_input checks matched PostgreSQL')
