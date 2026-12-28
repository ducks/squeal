"""Compare variadic calls, text formatting, quotation and diagnostics with PG."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, native=False):
    records = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c["name"], c["oid"]) for e in events if e['tag'] == 'T'
                      for c in e['columns']]
            errors = [(e['fields']['M'], e['fields'].get('H'), e['fields'].get('P'))
                      for e in events if e['tag'] == 'E']
            records.append((sql, None if code else fields, rows(events), errors))

        check("SELECT length(42)", "42883")
        check("SELECT 4 || 1.23", "42883")
        check("SELECT concat(NULL), concat_ws(NULL, NULL), concat_ws(',',NULL,NULL)")
        check("SELECT concat(1,'x',true,NULL,to_date('20240229','YYYYMMDD'))")
        check("SELECT concat_ws('/', VARIADIC ARRAY['a',NULL,'','é'])")
        check("SELECT concat(VARIADIC NULL::int[]), concat_ws(' ',VARIADIC '{}'::int[])")
        check("SELECT concat_ws(',', VARIADIC 10)", '42804')
        check("SELECT reverse('aé雪'), reverse(NULL::text), quote_literal('abc''')")
        check(r"SELECT quote_literal(E'a\\b'), quote_literal(NULL::text)")
        for n in (-2147483648, -3, -2, -1, 0, 1, 2, 3, 2147483647):
            check(f"SELECT right('雪éa', ({n})::integer), left('雪éa', ({n})::integer)")
        check("SELECT format('%s/%I/%L', 'x', 'Mixed Case', 'a''b')")
        check("SELECT format('%L%s',NULL,NULL), format('%% %s',false)")
        check("SELECT format('%2$s %1$s %s',VARIADIC ARRAY[10,20])")
        check("SELECT format('%s %s',VARIADIC ARRAY[true,false]::text[])")
        check("SELECT format('literal',VARIADIC NULL::text[])")
        check("SELECT format(string_agg('%s',':'),VARIADIC array_agg(i)) FROM generate_series(1,123) g(i)")
        for mask in ['%2$*1$s', '%2$*1$I', '%2$*1$L', '%*s', '%2$-8I', '%2$10s']:
            for width in ('NULL', '8', '-8'):
                check(f"SELECT format('{mask}',{width},'雪é')")
        for mask in ('%', '%1$', '%2$3', '%0$s', '%*0$s', '%q', '%4$s', '%*2s'):
            check(f"SELECT format('{mask}', 'x')", '22023')
        check("SELECT format('%I', NULL)", '22004')
        if native:
            assert error_code(query(client,"SELECT format('%2147483647s','x')")) == '54000'
    return records


def main():
    with tempfile.TemporaryDirectory() as root:
        base = Path(root)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        db = Server(base / 'native', base)
        try:
            actual = observe(db.port, True)
        finally:
            db.kill()
        for a, b in zip(actual, expected, strict=True):
            assert a == b, (a, b)
        print(len(actual), 'text and formatting comparisons passed')


if __name__ == '__main__':
    main()
