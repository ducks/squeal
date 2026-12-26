"""Live left(text, int4) comparisons against pinned PostgreSQL."""
import json
import struct
import tempfile
from contextlib import closing
from pathlib import Path

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    statements = []
    protocols = []
    with closing(Client(port)) as client:
        def sql(statement, code=None):
            events = query(client, statement)
            assert error_code(events) == code, (statement, events)
            statements.append((statement, code, rows(events)))

        for length in [-2147483648, -6, -5, -4, -1, 0, 1, 2, 3, 4, 5, 6, 2147483647]:
            sql(f"SELECT left('aé雪𐐀z', {length})")
        sql("SELECT left('', -1), left('', 4), left('a\u0301b', 1)")
        sql("SELECT left(NULL, 0), left('abc', NULL), left(NULL, NULL)")
        sql("""SELECT "left"('aéBC'::varchar(5), '2'), pg_catalog.left('ab', -1::int2)""")
        sql("""SELECT left('abc'::name, 2), left('abc'::"char", 2)""")
        sql("SELECT 'left'::regproc, 3060::regproc, 'pg_catalog.left'::regproc::oid")
        sql("SELECT left(left('abc', -1), 1)")
        for args in ['', "'abc'", "'abc',1,2", '42,1', "'abc',true", "'abc',1::bigint",
                     "'abc',1::oid", "'abc','2'::text"]:
            sql(f"SELECT left({args})", '42883')
        sql("SELECT left('abc', 'bad')", '22P02')
        sql("SELECT left('abc', '2147483648')", '22003')
        sql('CREATE TABLE labels (id int, value varchar(512), n int)')
        sql("INSERT INTO labels VALUES (1,'Snow雪',-1),(2,'abc',2),(3,NULL,2),(4,'def',NULL)")
        sql("INSERT INTO labels VALUES (5,'" + '雪' * 201 + "',200)")
        sql('SELECT id,"left"(value,200) FROM labels ORDER BY id')
        sql('CREATE VIEW prefixes AS SELECT id,left(value,n) AS prefix FROM labels')
        sql('SELECT * FROM prefixes ORDER BY id')
        sql("SELECT id FROM labels WHERE left(value,n) = 'ab' ORDER BY id")
        for binary in [False, True]:
            events = client.parse('SELECT left($1,$2)')
            assert error_code(events) is None, events
            events = client.describe('S')
            assert events[0]['parameter_oids'] == [25, 23], events
            count = struct.pack('!i', -1) if binary else b'-1'
            formats = [int(binary)]
            events += client.bind(['é雪a'.encode(), count], formats, formats)
            events += client.describe('P')
            events += client.execute()
            assert error_code(events) is None and rows(events) == [['é雪']], events
            protocols.append(frames(events))
            client.sync()
    return statements, protocols


def check():
    with tempfile.TemporaryDirectory(prefix='squeal-text-left-') as temporary:
        base = Path(temporary)
        pg = reference(base)
        try:
            expected, reference_protocols = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'squeal', base)
        try:
            actual, protocols = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        assert protocols == reference_protocols, (protocols, reference_protocols)
        return dict(statements=len(actual), protocol_comparisons=len(protocols), upstream_pass_credit=0)


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
