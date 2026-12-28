"""Compare xid and pg_snapshot with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile
import struct

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields if not code else [], rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        for value in ['2:4:2,2,3', '8:8:', '9:11:10', '10:11:', '1:9223372036854775807:3']:
            check(f"SELECT '{value}'::pg_snapshot")
        for value in ['0:1:', '9:8:', '2:4:4', '2:6:4,3', '12', '3:8:2']:
            check(f"SELECT '{value}'::pg_snapshot", '22P02')
        check("SELECT pg_snapshot_xmin('3:9:4'),pg_snapshot_xmax('3:9:4')")
        check("SELECT pg_snapshot_xip('3:9:4,5,8')")
        check("SELECT pg_snapshot_xip('3:9:')")
        check("SELECT pg_visible_in_snapshot(i::text::xid8, '3:9:4,5,8') FROM generate_series(1,10) s(i)")
        check("SELECT pg_visible_in_snapshot(pg_current_xact_id(),pg_current_snapshot())")
        check("SELECT pg_xact_status('1'),pg_xact_status('2')")
        for fmt,value in [(0,b'3:15:4,5,6'),(1,struct.pack('!i5q',3,3,15,4,5,6))]:
            assert not error_code(client.parse('SELECT $1::pg_snapshot', [5038]))
            assert not error_code(client.bind([value], [fmt], [fmt]))
            events=client.execute()
            assert not error_code(events),events
            results.append([e['value_hex'] for e in events if e['tag']=='D'])
            client.sync()
        for name, oid, value in [('xid', 28, b'\xff'*4), ('xid8', 5069, b'\xff'*8)]:
            check(f"SELECT '-1'::{name}, '0xFF'::{name}, '010'::{name}")
            check(f"SELECT 'no'::{name}", "22P02")
            check(f"SELECT '0x1{value.hex()}'::{name}", "22003")
            assert not error_code(client.parse(f'SELECT $1::{name}', [oid]))
            assert not error_code(client.bind([value], [1], [1]))
            events=client.execute()
            assert not error_code(events),events
            results.append([e['value_hex'] for e in events if e['tag']=='D'])
            client.sync()
        check("SELECT '123'::xid < '1000'::xid", "42883")
        check("SELECT '123'::xid8 < '1000'::xid8, xid8cmp('123','1000'), '4294967298'::xid8::xid")
        check("CREATE TABLE transaction_ids (id xid8)")
        check("INSERT INTO transaction_ids VALUES ('-1'),('10'),('2'),('100')")
        check("CREATE INDEX ON transaction_ids USING btree(id)")
        check("CREATE INDEX ON transaction_ids USING hash(id)")
        check("SET enable_seqscan=off")
        check("SELECT id FROM transaction_ids WHERE id='100'")
        check("SELECT min(id),max(id) FROM transaction_ids")
        check("SELECT id FROM transaction_ids ORDER BY id")
        for end in ['COMMIT','ROLLBACK']:
            check("BEGIN")
            check("SELECT pg_current_xact_id_if_assigned() IS NULL")
            ident = int(rows(query(client,"SELECT pg_current_xact_id()"))[0][0])
            assert rows(query(client,"SELECT pg_current_xact_id_if_assigned()")) == [[str(ident)]]
            record("in progress", query(client,f"SELECT pg_xact_status('{ident}')"))
            check(end)
            record(end, query(client,f"SELECT pg_xact_status('{ident}')"))
            with closing(NamedClient(port)) as other:
                record("peer " + end, query(other,f"SELECT pg_xact_status('{ident}')"))
        with closing(NamedClient(port)) as peer:
            record("peer begin",query(peer,"BEGIN"))
            disconnected = int(rows(query(peer,"SELECT pg_current_xact_id()"))[0][0])
        record("peer abort",query(client,f"SELECT pg_xact_status('{disconnected}')"))
        check("CREATE TABLE history_snapshots (id integer, snap pg_snapshot)")
        check("INSERT INTO history_snapshots VALUES (1,'4:7:4,6'),(2,'2:9:')")
        check("SELECT snap FROM history_snapshots ORDER BY id")
        check("SELECT id, pg_snapshot_xip(snap) FROM history_snapshots ORDER BY id")
        record("future",query(client,f"SELECT pg_xact_status('{ident+100000}')"),"22023")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-xid-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'xid and pg_snapshot observations matched PostgreSQL')


if __name__ == '__main__':
    main()
