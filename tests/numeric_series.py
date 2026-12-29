"""Probe numeric generate_series sources against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['length'], c['modifier'])
                      for e in events if e['tag'] == 'T' for c in e['columns']]
            parameters = [e["parameter_oids"] for e in events if e["tag"] == "t"]
            messages = [e['fields']['M'] for e in events if e['tag'] == 'E' and code == '22023']
            results.append((sql, fields, parameters, rows(events), code, messages))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        for args in [
            '0.0::numeric,4.0::numeric', '0.1::numeric,4.0::numeric,1.3::numeric',
            '4.0::numeric,-1.5::numeric,-2.2::numeric', '1,2,0.250', '3.00,1',
            '1::bigint,2.0,0.500', '2.0,1::bigint,-0.500', '1::numeric(4,2),2',
            '0.00,0.0000,-0.1', '1.0,2,-1', 'NULL,2.0,0', '1.0,NULL', '1.0,2,NULL',
            "'NaN'::numeric,NULL,1", '9007199254740992.0,9007199254740992.3,0.1',
        ]:
            check(f'SELECT * FROM generate_series({args})')
        for args in [
            '-100::numeric,100::numeric,0::numeric', "1,2,'NaN'::numeric",
            "'NaN'::numeric,2,1", "1,'NaN'::numeric,1", "'inf'::numeric,'inf'::numeric,1",
            "1,'inf'::numeric,1", "1,2,'-inf'::numeric",
        ]:
            check(f'SELECT * FROM generate_series({args})', '22023')
        for args in ['i,3', '1,i', '1,5,i', 'i+0.5,3.5,0.5']:
            check('SELECT * FROM generate_series(1::numeric,3::numeric) i, '
                  f'generate_series({args}) j')
        check('SELECT g.x FROM pg_catalog.generate_series(1,2,0.50) AS g(x)')
        check('SELECT generate_series(0,1,0.50)')
        check('SELECT count(*) FROM generate_series(1.0,10000)')
        sql = "SELECT * FROM generate_series($1,2.0,$2)"
        events = client.named_parse(sql, "series")
        assert error_code(events) is None, events
        events += client.named_describe("series")
        assert error_code(events) is None, events
        events += client.named_bind("series", values=(b"1.0", b"0.25"))
        assert error_code(events) is None, events
        events += client.named_execute()
        client.sync()
        record(sql, events)
        if native:
            for sources in ['generate_series(1.0,10001)',
                            'generate_series(1,2) i, generate_series(i,5002.0) j',
                            'generate_series(1e3600,1e3604,1e3600)']:
                assert error_code(query(client, f'SELECT count(*) FROM {sources}')) == '54000', sources
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-numeric-series-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(base / 'native', base)
        try:
            actual = observe(server.port, native=True)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'numeric series observations matched PostgreSQL')


if __name__ == '__main__':
    main()
