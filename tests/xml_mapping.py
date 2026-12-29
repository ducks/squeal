"""Compare XML mapping feature availability and typed inputs with PostgreSQL."""
from contextlib import closing
from pathlib import Path
import tempfile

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

        check("CREATE SCHEMA reports")
        check("CREATE DOMAIN flag_type AS boolean")
        check("CREATE DOMAIN report_day AS date")
        check("CREATE TABLE reports.test AS SELECT true::flag_type flag, '2024-01-01'::report_day AS day")
        check("INSERT INTO reports.test VALUES (false, '2024-03-01')")
        check("SELECT flag,day FROM reports.test ORDER BY flag::boolean")
        check("SELECT 'reports.test'::regclass")
        check("SELECT 'log'::refcursor")
        check("SELECT table_to_xml('reports.test', false, false, '')", "0A000")
        check("SELECT table_to_xml('reports.missing', true, false, '')", "42P01")
        check("SELECT table_to_xmlschema('reports.test', false, false, NULL)")
        check("SELECT query_to_xml('SELECT 1', false, true, '')", "0A000")
        check("SELECT query_to_xml_and_xmlschema('SELECT 2', true, true, '')", "0A000")
        check("SELECT schema_to_xmlschema('reports', false, true, '')", "0A000")
        check("SELECT xmlforest(flag, day) FROM reports.test", "0A000")
        check("DECLARE log CURSOR WITH HOLD FOR SELECT * FROM reports.test ORDER BY flag::boolean")
        check("SELECT cursor_to_xml('log'::refcursor, 1, true, false, '')", "0A000")
        check("SELECT cursor_to_xmlschema('log'::refcursor, false, true, '')", "0A000")
        check("FETCH ALL FROM log")
        check("CLOSE log")
        check("SELECT cursor_to_xml('log'::refcursor, 1, true, false, '')", "34000")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-xml-mapping-') as temp:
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
        print(len(expected), 'XML mapping observations matched PostgreSQL')


if __name__ == '__main__':
    main()
