"""Compare explicit Cartesian products and joined column bindings."""
from query_comparison import compare
from storage import ROOT


def queries():
    sql = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/interval.sql').read_text()
    block = sql[sql.index('SELECT lhst.i lhs,'):].split(';')[0]
    result = [s for s in sql.splitlines() if s.startswith(('CREATE TABLE INFINITE_INTERVAL_TBL',
                                                           'INSERT INTO INFINITE_INTERVAL_TBL'))]
    result.extend([
        block,
        "CREATE TABLE a (k int)",
        "CREATE TABLE b (v text)",
        "INSERT INTO a VALUES (2), (1), (NULL), (1)",
        "SELECT * FROM a CROSS JOIN b",
        "INSERT INTO b VALUES ('x'), ('y')",
        "SELECT * FROM a CROSS JOIN b ORDER BY k, v",
        "SELECT x.k, y.v FROM a x CROSS JOIN b y WHERE x.k > 1 ORDER BY y.v",
        "SELECT count(*) FROM a CROSS JOIN b CROSS JOIN a a2",
        "SELECT a.k, b.v, c.k FROM a CROSS JOIN b JOIN a c ON a.k=c.k ORDER BY 1,2",
        "SELECT * FROM a CROSS JOIN b ON true",
        "SELECT * FROM a CROSS JOIN b USING (k)",
    ])
    return result


if __name__ == '__main__':
    compare(queries(), 'cross join')
