"""Default storage settings against real PostgreSQL and native durable tables."""
import json
import sys
import tempfile
from pathlib import Path
from copy_cases import error_code, query
from disabled_timeout import normalized
from extended_protocol_reference import Client
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify(reference_only=False):
    report = {'comparisons': 0, 'unsupported_alternatives': [], 'reference': [], 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = None if reference_only else Server(base / 'squeal', base)
        clients = [Client(pg.port)] + ([] if sq is None else [Client(sq.port)])
        try:
            def compare(sql, code=None):
                events = [query(c, sql) for c in clients]
                assert all(error_code(e) == code for e in events), (sql, events)
                if len(events) == 2:
                    assert normalized(events[0]) == normalized(events[1]), (sql, events)
                    report['comparisons'] += 1
                report['reference'].append({'sql': sql, 'events': events[0]})

            compare('SHOW MAX_IDENTIFIER_LENGTH')
            compare('SET max_identifier_length = 63', '55P02')
            compare('RESET max_identifier_length', '55P02')
            # PostgreSQL sends RowDescription before this execution error.
            sql = "SELECT set_config('max_identifier_length','32',false)"
            failures = [query(c, sql) for c in clients]
            assert all(error_code(e) == '55P02' for e in failures)
            assert failures[0][0]['tag'] == 'T'
            if sq is not None:
                assert normalized(failures[0][1:]) == normalized(failures[1])
            report['set_config_error'] = [normalized(e) for e in failures]
            compare('RESET ALL')
            compare('SHOW max_identifier_length')
            for name in ['default_tablespace', 'default_table_access_method']:
                compare('SHOW ' + name)
            for sql in ["SET default_tablespace='pg_default'", 'SHOW default_tablespace',
                        'BEGIN', "SET LOCAL default_tablespace='';", 'SHOW default_tablespace',
                        'COMMIT', 'SHOW default_tablespace', 'BEGIN', "SET default_tablespace=''",
                        'ROLLBACK', 'SHOW default_tablespace', 'BEGIN', "SET default_tablespace=''",
                        "SET LOCAL default_tablespace='pg_default'", 'SHOW default_tablespace',
                        'COMMIT', 'SHOW default_tablespace', 'SET default_tablespace=PG_DEFAULT',
                        'SHOW default_tablespace', 'RESET default_tablespace', 'SHOW default_tablespace',
                        "SELECT set_config('default_tablespace','pg_default',false)", 'SHOW default_tablespace',
                        "SELECT set_config('default_tablespace','',true)", 'SHOW default_tablespace',
                        'RESET ALL', 'SHOW default_tablespace', 'SET default_table_access_method=HEAP',
                        'SHOW default_table_access_method', 'SET default_table_access_method=DEFAULT',
                        'BEGIN', "SET LOCAL default_table_access_method='heap'", 'COMMIT',
                        'RESET default_table_access_method', 'SHOW default_table_access_method']:
                compare(sql)
            compare("SET default_table_access_method=''", '22023')
            compare('SHOW default_table_access_method')
            for method in ['btree', 'hash', 'missing', 'HEAP', ' heap', 'heap ', 'I do not exist AM']:
                compare(f"SET default_table_access_method='{method}'", '55000' if method in ['btree', 'hash'] else '22023')
                compare('SHOW default_table_access_method')
            for name, values in [('default_tablespace', ['pg_global', 'missing', 'PG_DEFAULT', ' pg_default', 'pg_default '])]:
                for value in values:
                    sql = f"SET {name}='{value}'"
                    events = query(clients[0], sql)
                    report['reference'].append({'sql': sql, 'events': events})
                    if sq is not None:
                        actual = query(clients[1], sql)
                        assert error_code(actual) == '0A000', (sql, actual)
                    report['unsupported_alternatives'].append({'sql': sql, 'reference_sqlstate': error_code(events)})
                    assert error_code(query(clients[0], 'RESET ' + name)) is None
            if sq is not None:
                for name in ['default_tablespace', 'default_table_access_method']:
                    compare('SHOW ' + name)
                for value in ['', 'pg_default']:
                    compare(f"SET default_tablespace='{value}'")
                    table = 'native_empty' if not value else 'native_explicit'
                    compare(f'CREATE TABLE {table}(n int, label text)')
                    compare(f"INSERT INTO {table} VALUES(1,'stored')")
                    compare(f'SELECT coalesce(n,NULL),coalesce(label,NULL) FROM {table}')
                for c in clients:
                    assert error_code(c.parse("SELECT set_config('default_tablespace',$1,$2)")) is None
                    assert error_code(c.bind((b'pg_default', b'false'))) is None
                    assert error_code(c.execute()) is None
                    c.sync()
                compare('SHOW default_tablespace')
                clients[1].close()
                sq.kill()
                sq = Server(base / 'squeal', base)
                clients[1] = Client(sq.port)
                assert error_code(query(clients[0], 'RESET ALL')) is None
                compare('SHOW default_tablespace')
                compare('SHOW default_table_access_method')
                for table in ['native_empty', 'native_explicit']:
                    compare(f'SELECT coalesce(n,NULL),coalesce(label,NULL) FROM {table}')
        finally:
            for c in clients: c.close()
            if sq is not None: sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify('--reference-only' in sys.argv), indent=2))
