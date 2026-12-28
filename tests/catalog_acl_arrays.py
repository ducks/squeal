"""Compare catalog array through restart."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    seen = []
    with closing(NamedClient(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            fields = [(c['name'], c['oid']) for e in events if e['tag'] == 'T' for c in e['columns']]
            seen.append((sql, fields, rows(events), code))

        if not restarted:
            check("CREATE ROLE reader")
            check("CREATE TABLE docs(i int)")
            check("CREATE TABLE groups(id int)")
            check("CREATE TABLE titles(gid int, title text)")
            check("INSERT INTO groups VALUES (1),(2),(3),(null)")
            check("INSERT INTO titles VALUES (1,'two'),(1,'one'),(2,null),(null,'skip')")
            check("GRANT SELECT ON docs TO reader")
        check("SELECT pg_get_userbyid(10::oid),pg_get_userbyid(999999::oid),pg_get_userbyid(null::oid)")
        check("SELECT pg_get_userbyid(oid) FROM pg_roles WHERE rolname='reader'")
        check("SELECT array_length(relacl,1), array_to_string(relacl,',') FROM pg_class WHERE relname='docs'")
        check("SELECT array_length(ARRAY[[1,2],[3,4]],2),array_length(ARRAY[1],0),"
              "array_length(ARRAY[1],2),array_length(ARRAY[]::text[],1)")
        check("SELECT array_to_string(ARRAY(SELECT polname || ':' || CASE WHEN polroles <> '{0}' "
              "THEN array_to_string(ARRAY(SELECT rolname FROM pg_roles WHERE oid=ANY(polroles) "
              "ORDER BY 1),',') ELSE '' END FROM pg_policy WHERE polrelid=c.oid),',') "
              "FROM pg_class c WHERE relname='docs'")
        check("SELECT g.id,array_to_string(ARRAY(SELECT title || '!' FROM titles WHERE gid=g.id "
              "AND title IS NOT NULL ORDER BY 1),',') FROM groups g ORDER BY g.id")
        check("SELECT array_to_string(ARRAY(SELECT attname || ':' || array_to_string(attacl,',') "
              "FROM pg_attribute WHERE attrelid=c.oid AND NOT attisdropped AND attacl IS NOT NULL),"
              "',' ) FROM pg_class c WHERE relname='docs'")
    return seen


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-catalog-arrays-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, True)
        finally:
            pg.kill()
        actual = []
        for restart in [False, True]:
            db = Server(base / 'native', base)
            try:
                actual.extend(observe(db.port, restart))
            finally:
                db.kill()
        for a, b in zip(expected, actual, strict=True):
            assert a == b, (a, b)
        print(len(expected), 'catalog array observations matched PostgreSQL')


if __name__ == '__main__':
    main()
