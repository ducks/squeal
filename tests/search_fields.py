"""Compare text predicates and custom field joins against PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import shutil
import sys
import tempfile

from copy_cases import error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference

FIELDS = r"""SELECT "user_custom_fields".* FROM "user_custom_fields"
INNER JOIN user_fields ON user_fields.id = REPLACE(user_custom_fields.name, 'user_field_', '')::INTEGER
WHERE "user_custom_fields"."user_id" = 2 AND (user_fields.searchable = TRUE)
AND (user_custom_fields.name ~ '^user_field_\d+$')"""


def observe(port):
    result = []
    with closing(Client(port)) as client:
        def check(sql, code=None):
            events = query(client, sql)
            assert error_code(events) == code, (sql, events)
            result.append((sql, code, rows(events)))
            return rows(events)

        check("SELECT replace('aaa','aa','x'), replace('a雪雪','雪','é'), replace('aa','','b')")
        check("SELECT replace(NULL,'abc',''), replace('a',NULL,'c'), replace('a','a',NULL)")
        check("SELECT pg_catalog.replace('abca'::varchar, 'a', 'ha')")
        check("SELECT replace(2,'a','b')", '42883')
        check("SELECT replace('x','x')", '42883')
        check("SELECT NULL ~ 'x', 'x' ~ NULL, 'x' ~ 'X', 'x' ~ ''")
        check("SELECT 42 ~ '4'", '42883')
        check("SELECT 'a' ~ '*a'", '2201B')
        check("SELECT 'a' ~ '\\'", '2201B')
        check("CREATE TABLE probes (seq integer, input varchar, pattern text)")
        texts = ['', '0', '01a', 'a', 'b', 'ab', 'aba', 'abc', 'aé', '雪', 'a\nb',
                 'a\n', 'a.', '١', 'user_field_123', 'user_field_123a', 'xuser_field_123']
        patterns = ['^', '$', '^$', '.', '^.$', '^a.b$', 'a*', '^a+b?$', 'ab?$',
                    'ab+', 'a.*a', r'\d+', r'^\d+$', r'\.', r'^user_field_\d+$']
        cases = [(t, p) for t in texts for p in patterns]
        check("INSERT INTO probes VALUES " + ','.join(f"({i},'{t}','{p}')" for i, (t, p) in enumerate(cases)))
        for offset in range(0, len(cases), 50):
            check(f"SELECT seq,input ~ pattern FROM probes ORDER BY seq LIMIT 50 OFFSET {offset}")
        check("CREATE TABLE user_custom_fields (user_id int, name varchar, value text)")
        check("CREATE TABLE user_fields (id int, searchable boolean)")
        check("INSERT INTO user_fields VALUES (1,true),(2,false),(3,true)")
        check("INSERT INTO user_custom_fields VALUES (2,'unrelated','no'),(2,'user_field_1','yes'),"
              "(2,'user_field_1b','no'),(2,'user_field_2','no'),(2,'user_field_9','no'),"
              "(2,NULL,'no'),(3,'user_field_3','no')")
        assert check(FIELDS) == [['2', 'user_field_1', 'yes']]
        assert error_code(client.parse(FIELDS.replace('= 2', '= $1'))) is None
        events = client.describe('S')
        assert events[0]['parameter_oids'] == [23], events
        events += client.bind([b'2'])
        events += client.execute()
        assert error_code(events) is None, events
        assert rows(events) == [['2', 'user_field_1', 'yes']]
        result.append(('prepared join', rows(events)))
        client.sync()
        check("INSERT INTO user_custom_fields VALUES (4,'user_field_9999999999','overflow')")
        check(FIELDS.replace('= 2', '= 4'), '22003')
        for binary in [False, True]:
            assert error_code(client.parse("SELECT $1 ~ $2, replace($1, $3, $4)")) is None
            events = client.describe('S')
            assert events[0]['parameter_oids'] == [25] * 4, events
            fmt = [int(binary)]
            events += client.bind([b'user_field_123', rb'^user_field_\d+$', b'user_field_', b''], fmt, fmt)
            events += client.describe('P')
            events += client.execute()
            assert error_code(events) is None, events
            result.append(('prepared', frames(events)))
            client.sync()
    return result


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-fields-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            for left, right in zip(expected, observe(sq.port), strict=True):
                assert left == right, (left, right)
        finally:
            sq.kill()
        print(len(expected), 'text and field observations matched PostgreSQL')
        if len(sys.argv) > 1:
            store = base / 'restore'
            shutil.copytree(sys.argv[1], store)
            sq = Server(store, base)
            try:
                result = sq.query(FIELDS)
                assert result.returncode == 0 and not result.stdout.strip(), result
                print('Restored custom field lookup returned zero rows')
            finally:
                sq.kill()


if __name__ == '__main__':
    main()
