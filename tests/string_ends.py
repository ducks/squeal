"""Compare SQL TRIM syntax and bytea and text overloads with PostgreSQL."""
from query_comparison import compare
from storage import ROOT


def queries():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/strings.sql'
    result = [line for line in source.read_text().splitlines()
              if line.startswith(('SELECT reverse(', 'SELECT TRIM('))]
    result.extend([
        "SELECT reverse('A雪😊'), reverse(NULL::text), reverse(NULL::bytea)",
        "SELECT reverse(decode('00ff80ab10','hex'))",
        "SELECT trim('  word  '), trim(from '  word  '), trim('xxyxx','x')",
        "SELECT trim('ab' from 'baXYab'), trim(leading 'xy' from 'xyxyAZxy')",
        "SELECT trim(trailing '雪' from '雪hey雪雪'), trim(NULL::text)",
        "SELECT trim(both decode('00ff','hex') FROM decode('00ff41ff00','hex'))",
    ])
    for name in ('ltrim', 'rtrim', 'btrim'):
        for text, chars in [('aaa', 'a'), ('xx', ''), ('   ', ' '), ('', 'x'),
                            ('abZaba', 'ab'), ('雪😊A雪雪', '😊雪'), ('x\ty\tx', 'x')]:
            result.append(f"SELECT {name}('{text}', '{chars}')")
        result.append(f"SELECT pg_catalog.{name}(' xyz '), {name}('abc', NULL::text)")
        for data, cut in [('00ff4100ff', '00ff'), ('ffff', 'ff'), ('', ''), ('ab00', '')]:
            result.append(f"SELECT {name}(decode('{data}','hex'), decode('{cut}','hex'))")
    return result


if __name__ == '__main__':
    compare(queries(), 'string end')
