"""Compare real table/column comment lifecycle with PostgreSQL."""
import json
import tempfile
from pathlib import Path
from copy_cases import error_code, query
from disabled_timeout import normalized
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def qualify():
    report = {'comparisons': 0, 'errors': [], 'upstream_pass_credit': 0}
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        sq = Server(base / 'squeal', base)
        clients = [NamedClient(pg.port), NamedClient(sq.port)]
        try:
            def compare(sql, expected=None, code=None):
                events = [query(c, sql) for c in clients]
                assert all(error_code(e) == code for e in events), (sql, events)
                if code is None:
                    assert normalized(events[0]) == normalized(events[1]), (sql, events)
                    if expected is not None:
                        assert rows(events[0]) == expected, (sql, events)
                    report['comparisons'] += 1
                else:
                    report['errors'].append({'sql': sql, 'sqlstate': code})

            read = "SELECT coalesce(objsubid,NULL),coalesce(description,NULL) FROM pg_description WHERE classoid=1259::oid AND objoid='notes'::regclass ORDER BY objsubid"
            compare('CREATE TABLE notes (id int, body text)')
            compare(read, [])
            compare("COMMENT ON TABLE notes IS 'table'")
            compare("COMMENT ON COLUMN public.notes.body IS 'column''s text'")
            compare(read, [['0', 'table'], ['2', "column's text"]])
            for operation in ["COMMENT ON TABLE notes IS 'changed'", "COMMENT ON TABLE notes IS NULL", 'DROP TABLE notes']:
                compare('BEGIN')
                compare(operation)
                compare('ROLLBACK')
                compare(read, [['0', 'table'], ['2', "column's text"]])
            compare("COMMENT ON TABLE notes IS ''")
            compare(read, [['2', "column's text"]])
            compare('COMMENT ON COLUMN notes.body IS NULL')
            compare(read, [])
            for sql, code in [('COMMENT ON TABLE absent IS NULL', '42P01'), ('COMMENT ON COLUMN notes.absent IS NULL', '42703')]:
                compare(sql, code=code)
            compare('CREATE TABLE "odd.table" ("odd.column" text)')
            compare('COMMENT ON COLUMN public."odd.table"."odd.column" IS \'quoted\'')
            compare("SELECT coalesce(description,NULL) FROM pg_description WHERE classoid=1259::oid AND objoid='\"odd.table\"'::regclass", [['quoted']])
            for c in clients:
                assert error_code(c.named_parse("COMMENT ON TABLE notes IS 'prepared'", 'comment')) is None
                assert error_code(c.named_describe('comment')) is None
                c.sync()
            compare(read, [])
            for c in clients:
                assert error_code(c.named_bind('comment')) is None
                assert error_code(c.named_execute()) is None
                c.sync()
            compare(read, [['0', 'prepared']])
            compare("SET search_path=''")
            compare("COMMENT ON TABLE notes IS 'hidden'", code='42P01')
            compare("COMMENT ON TABLE public.notes IS 'qualified'")
            compare('SET search_path=public')
            compare(read, [['0', 'qualified']])
            compare('DROP TABLE notes')
            compare('CREATE TABLE notes (id int, body text)')
            compare(read, [])
        finally:
            for c in clients: c.close()
            sq.kill()
            pg.kill()
    return report


if __name__ == '__main__':
    print(json.dumps(qualify(), indent=2))
