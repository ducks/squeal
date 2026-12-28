"""Compare builtin collation semantics on UTF8 databases."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(server, restart=None):
    checks = []

    def check(sql, code=None):
        events = query(client, sql)
        assert error_code(events) == code, (sql, events)
        checks.append((sql, rows(events), code))

    with closing(NamedClient(server.port)) as client:
        check("CREATE COLLATION test_fold (provider=builtin,locale='PG_UNICODE_FAST')")
        check("CREATE TABLE letters(word text COLLATE pg_unicode_fast)")
        check("INSERT INTO letters VALUES ('straße'), ('ΑΣ'), ('Ǆxx')")
    if restart:
        server.kill()
        server = restart()
    try:
        with closing(NamedClient(server.port)) as client:
            check("SELECT lower(word), upper(word), initcap(word), casefold(word) "
                  "FROM letters ORDER BY word")
            for name in ['test_fold', 'pg_c_utf8', 'pg_unicode_fast', '"C"']:
                for text in ['iİı', 'Ⱥßẞ', 'Ǆxx 123abc', 'ӔωΣ', 'ΑΣΑ', '１z', 'ὈΔΥΣΣΕΎΣ']:
                    arg = f"'{text}' COLLATE {name}"
                    check(f"SELECT lower({arg}), upper({arg}), initcap({arg}), casefold({arg})")
                for value, op, pattern in [('Α', '~', '[[:alpha:]]'), ('൧', '~', '[[:digit:]]'),
                                           ('=', '!~', '[[:punct:]]'), ('B', '~*', '[a-z]')]:
                    check(f"SELECT '{value}' {op} '{pattern}' COLLATE {name}")
            check("DROP COLLATION test_fold")
    finally:
        server.kill()
    return checks


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        expected = observe(reference(root))

        def start():
            return Server(root / 'store', root)

        actual = observe(start(), start)
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), 'builtin collation checks matched PostgreSQL across restart')
