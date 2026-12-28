"""Compare login event DDL, startup notices, serial rows and durable reconnects."""
from contextlib import closing
from pathlib import Path
import socket
import struct
import tempfile

from copy_cases import query, error_code
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


class Login(NamedClient):
    def __init__(self, port, skip=False):
        self.events = []
        self.sock = socket.create_connection(('127.0.0.1', port), timeout=5)
        payload = struct.pack('!I', 196608) + b'user\0tester\0database\0postgres\0\0'
        if skip:
            payload = payload[:-1] + b'options\0-c event_triggers=off\0\0'
        self.sock.sendall(struct.pack('!I', len(payload) + 4) + payload)
        self.startup = self.read_until({'Z', 'E'})


def observe(port, reconnect):
    records = []

    def connect():
        client = Login(port)
        assert not error_code(client.startup), client.startup
        records.append(('login', [(e['fields']['C'], e['fields']['M'])
                                  for e in client.startup if e['tag'] == 'N']))
        return closing(client)

    def check(sql, code=None):
        events = query(client, sql)
        assert error_code(events) == code, (sql, events)
        records.append((sql, code, rows(events)))

    flag = "SELECT dathasloginevt FROM pg_database WHERE datname='postgres'"
    events = """SELECT evtname, evtevent, evtenabled, evtowner, p.proname, p.prorettype
                FROM pg_event_trigger e JOIN pg_proc p ON e.evtfoid=p.oid
                WHERE evtevent='login' ORDER BY 1"""
    state = 'SELECT id, who, site FROM arrivals ORDER BY id'
    with connect() as client:
        check(flag)
        check("CREATE TABLE arrivals(id serial, who text, site text)")
        check("GRANT SELECT ON arrivals TO PUBLIC")
        check("SELECT relacl FROM pg_class WHERE relname='arrivals'")
        check("""CREATE FUNCTION arrive() RETURNS event_trigger LANGUAGE plpgsql AS $$
                 BEGIN
                    INSERT INTO public.arrivals(who,site) VALUES (session_user, 'remote');
                    RAISE NOTICE 'signed in';
                 END; $$""")
        check("CREATE FUNCTION greet() RETURNS event_trigger AS $$BEGIN RAISE NOTICE 'open'; END;$$ LANGUAGE plpgsql")
        check("BEGIN")
        check("CREATE EVENT TRIGGER rolled ON login EXECUTE FUNCTION arrive()")
        check(flag)
        check("ROLLBACK")
        check(flag)
        check("CREATE EVENT TRIGGER z_arrive ON login EXECUTE PROCEDURE arrive()")
        check("ALTER EVENT TRIGGER z_arrive ENABLE ALWAYS")
        check("CREATE EVENT TRIGGER a_greet ON login EXECUTE FUNCTION greet()")
        check("CREATE EVENT TRIGGER a_greet ON login EXECUTE FUNCTION greet()", '42710')
        check("DROP FUNCTION arrive()", '2BP01')
        check(events)
        check(state)
    port = reconnect(port)
    with connect() as client:
        check(flag)
        check(state)
        check('ALTER EVENT TRIGGER a_greet DISABLE')
        check(events)
    with connect() as client:
        check(state)
        check("ALTER EVENT TRIGGER z_arrive DISABLE")
    with connect() as client:
        check(flag)
        check(state)
        check("ALTER EVENT TRIGGER z_arrive ENABLE")
        check(flag)
    with connect() as client:
        check(state)
        check("""CREATE FUNCTION failed() RETURNS event_trigger AS $$BEGIN
            INSERT INTO missing_log(who) VALUES(SESSION_USER);
            END;$$ LANGUAGE plpgsql""")
        check('CREATE EVENT TRIGGER zz_failed ON login EXECUTE FUNCTION failed()')
        with closing(Login(port)) as blocked:
            assert error_code(blocked.startup) == '42P01', blocked.startup
        with closing(Login(port, skip=True)) as recovery:
            assert not error_code(recovery.startup), recovery.startup
            result = query(recovery, state)
            assert not error_code(result)
            records.append(('startup rollback', rows(result)))
            assert not error_code(query(recovery, 'DROP EVENT TRIGGER zz_failed'))
        check('DROP FUNCTION failed()')
        check('DROP TABLE arrivals')
        check('DROP EVENT TRIGGER a_greet')
        check('DROP EVENT TRIGGER z_arrive')
        check('DROP FUNCTION arrive()')
        check('DROP FUNCTION greet()')
        check(flag)
    with connect() as client:
        check(flag)
        check(events)
    return records


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-login-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port, lambda port: port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)

        def restart(_):
            nonlocal db
            db.kill()
            db = Server(base / 'native', base)
            return db.port

        try:
            actual = observe(db.port, restart)
        finally:
            db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'startup and login trigger observations matched including native restart')


if __name__ == '__main__':
    main()
