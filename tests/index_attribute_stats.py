"""Compare fixed statistics on analyzed and restored expression index keys."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(NamedClient(port)) as client:
        def record(sql, events, code=None):
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid'], c['modifier']) for e in events
                      if e['tag'] == 'T' for c in e['columns']]
            results.append((sql, fields, rows(events), code))

        def check(sql, code=None):
            record(sql, query(client, sql), code)

        def inspect():
            check("SELECT tablename,attname,inherited,null_frac,avg_width,n_distinct FROM pg_stats "
                  "WHERE schemaname='measures' AND tablename IN ('shifted','replica','folded') "
                  "ORDER BY tablename,attname")
            for index in ['shifted','replica','folded']:
                check("SELECT staattnum,stainherit,stanullfrac,stawidth,stadistinct FROM pg_statistic "
                      f"WHERE starelid='measures.{index}'::regclass ORDER BY staattnum")

        restore = ("SELECT pg_restore_attribute_stats('schemaname','measures',"
                   "'relname','replica','inherited',false,")
        clear = "SELECT pg_clear_attribute_stats('measures','replica','expr',false)"
        if not restart:
            check("CREATE SCHEMA measures")
            check("CREATE TABLE measures.samples (id int,n int,label text)")
            check("CREATE TABLE measures.empty (id int,n int,label text)")
            check("CREATE INDEX shifted ON measures.samples (id,(n+2))")
            check("CREATE INDEX replica ON measures.empty (id,(n+2))")
            check("CREATE INDEX folded ON measures.samples (lower(label))")
            check("INSERT INTO measures.samples VALUES (1,8,'A'), (2,NULL,'a'), "
                  "(3,9,'BC'), (4,8,NULL)")
            check("ANALYZE measures.samples")
            inspect()
            check(restore + "'attnum',2::smallint,'null_frac',0.25::real,'avg_width',4)")
            check(restore + "'attname','expr','n_distinct',-0.5::real,"
                  "'most_common_vals','{10,11}', 'most_common_freqs','{0.5,0.25}'::real[])")
            inspect()
            check("BEGIN")
            check(clear)
            inspect()
            check("ROLLBACK")
        inspect()
        check("SELECT most_common_vals::text,most_common_freqs FROM pg_stats "
              "WHERE schemaname='measures' AND tablename='replica'")
        if restart:
            check(clear)
            inspect()
            check("DROP TABLE measures.empty")
            check("DROP TABLE measures.samples")
    return results


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-index-statistics-') as temp:
        base = Path(temp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        server = Server(base / 'store', base)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        server = Server(base / 'store', base)
        try:
            actual.extend(observe(server.port, True))
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'index statistics observations matched PostgreSQL')


if __name__ == '__main__':
    main()
