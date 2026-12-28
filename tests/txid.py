"""Compare txid snapshot with PostgreSQL."""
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
            check(f"SELECT '{value}'::txid_snapshot")
        for value in ['0:1:', '9:8:', '2:4:4', '2:6:4,3', '12', '3:8:2']:
            check(f"SELECT '{value}'::txid_snapshot", '22P02')
        check("SELECT txid_snapshot_xmin('3:9:4'),txid_snapshot_xmax('3:9:4')")
        check("SELECT txid_snapshot_xip('3:9:4,5,8')")
        check("SELECT txid_snapshot_xip('3:9:')")
        check("SELECT txid_visible_in_snapshot(i, '3:9:4,5,8') FROM generate_series(1,10) s(i)")
        check("SELECT txid_visible_in_snapshot(txid_current(),txid_current_snapshot())")
        check("SELECT txid_status(1),txid_status(2)")
        for fmt,value in [(0,b'3:15:4,5,6'),(1,struct.pack('!i5q',3,3,15,4,5,6))]:
            assert not error_code(client.parse('SELECT $1::txid_snapshot', [2970]))
            assert not error_code(client.bind([value], [fmt], [fmt]))
            events=client.execute()
            assert not error_code(events),events
            results.append([e['value_hex'] for e in events if e['tag']=='D'])
            client.sync()
        check("""CREATE FUNCTION require_zero(integer) RETURNS void LANGUAGE plpgsql AS $$
          BEGIN
            PERFORM 1 / $1;
            RAISE EXCEPTION 'expected zero';
          EXCEPTION WHEN division_by_zero THEN
            RAISE NOTICE 'zero divisor';
          END;
        $$""")
        events = query(client, "SELECT require_zero(0)")
        assert [e['fields']['M'] for e in events if e['tag']=='N'] == ['zero divisor'],events
        record("handled",events)
        check("SELECT require_zero(1)", "P0001")
        check("DROP FUNCTION require_zero(integer)")
        for end in ['COMMIT','ROLLBACK']:
            check("BEGIN")
            check("SELECT txid_current_if_assigned() IS NULL")
            ident = int(rows(query(client,"SELECT txid_current()"))[0][0])
            assert rows(query(client,"SELECT txid_current_if_assigned()")) == [[str(ident)]]
            record("in progress", query(client,f"SELECT txid_status({ident})"))
            check(end)
            record(end, query(client,f"SELECT txid_status({ident})"))
            with closing(NamedClient(port)) as other:
                record("peer " + end, query(other,f"SELECT txid_status({ident})"))
        with closing(NamedClient(port)) as peer:
            record("peer begin",query(peer,"BEGIN"))
            disconnected = int(rows(query(peer,"SELECT txid_current()"))[0][0])
        record("peer abort",query(client,f"SELECT txid_status({disconnected})"))
        check("CREATE TABLE history_snapshots (id integer, snap txid_snapshot)")
        check("INSERT INTO history_snapshots VALUES (1,'4:7:4,6'),(2,'2:9:')")
        check("SELECT snap FROM history_snapshots ORDER BY id")
        check("SELECT id, txid_snapshot_xip(snap) FROM history_snapshots ORDER BY id")
        record("future",query(client,f"SELECT txid_status({ident+100000})"),"22023")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-txid-') as temp:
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
        print(len(expected), 'txid snapshot observations matched PostgreSQL')


if __name__ == '__main__':
    main()
