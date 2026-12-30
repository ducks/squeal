"""Compare scalar dynamic SQL and verify rejection of unimplemented commands."""
from pathlib import Path
import tempfile

from query_comparison import compare, observe
from storage import ROOT, Server


FUNCTION = """CREATE FUNCTION render_scalar(input text) RETURNS text AS $body$
DECLARE answer text;
BEGIN
 EXECUTE 'SELECT ' || input INTO answer;
 RETURN answer;
EXCEPTION WHEN OTHERS THEN
 RETURN SQLERRM;
END; $body$ LANGUAGE plpgsql"""


def queries():
    sql = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql').read_text()
    block = sql[sql.index('CREATE FUNCTION eval('):sql.index('-- time +/- infinite interval')]
    definition, statements = block.split('LANGUAGE plpgsql;', 1)
    result = ['SET IntervalStyle TO postgres_verbose', 'SET TimeZone TO UTC',
              definition + 'LANGUAGE plpgsql;']
    result.extend(s.strip() for s in statements.split(';') if s.strip())
    result.extend([FUNCTION, 'SELECT render_scalar(NULL)', "SELECT render_scalar('NULL')"])
    for expr in ['3 + 4', '123 - (4 + 7)', "'abc' || 'xyz'", "'bad'::integer",
                 '2147483647 + 1', "interval '2 days' - interval '3 hours'",
                 "date '2000-02-28' + interval '1 day'", "timestamp 'infinity' - interval 'infinity'"]:
        result.append("SELECT render_scalar('" + expr.replace("'", "''") + "')")
    return result


if __name__ == '__main__':
    compare(queries(), 'dynamic expression')
    with tempfile.TemporaryDirectory() as tmp:
        server = Server(Path(tmp) / 'db', Path(tmp))
        try:
            probes = ["SELECT render_scalar('1; SELECT 2')", "SELECT render_scalar('1 FROM pg_type')",
                      "SELECT render_scalar('now()')", "SELECT render_scalar('1, 2')"]
            results = observe(server.port, [FUNCTION, *probes, "SELECT render_scalar('9 - 3')"])
            for sql, error in results[1:-1]:
                assert error[0] == '0A000', (sql, error)
            assert results[-1][1][1] == [['6']], results[-1]
        finally:
            server.kill()

        server = Server(Path(tmp) / 'db', Path(tmp))
        try:
            recovered = observe(server.port, [
                "SELECT render_scalar('7 + 2')",
                "SELECT render_scalar('1; DROP FUNCTION render_scalar(text)')",
                "SELECT render_scalar('1 FROM pg_class')",
                "SELECT render_scalar('render_scalar(''1'')')",
                "SELECT render_scalar('1' || repeat(' ', 17000))",
                "SELECT render_scalar('42')",
            ])
            assert recovered[0][1][1] == [['9']], recovered[0]
            assert [r[0] for _, r in recovered[1:5]] == ['0A000'] * 3 + ['54000'], recovered
            assert recovered[-1][1][1] == [['42']], recovered[-1]
            print('Dynamic SQL limits and restart passed')
        finally:
            server.kill()
