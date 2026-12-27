"""Compare UTF-8 LIKE and ILIKE expressions and partial uniqueness with PostgreSQL 18.7."""
import json
import tempfile
from contextlib import closing
from pathlib import Path

from copy_cases import copy, error_code, frames, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restart=False):
    results = []
    with closing(Client(port)) as client:
        def sql(statement, code=None):
            events = query(client, statement)
            assert error_code(events) == code, (statement, events)
            results.append((statement, code, rows(events)))

        def check_copy(data, code=None):
            events = copy(client, 'fields', data.encode(), chunk=1)
            assert error_code(events) == code, (data, events)
            results.append(('COPY', code))

        if restart:
            sql("INSERT INTO fields VALUES (3,'slackÄthread雪id!')", '23505')
            sql("INSERT INTO fields VALUES (4,'slack_thread_id_'),(4,'other'),(4,'other')")
            sql("SELECT * FROM fields ORDER BY topic_id,name")
            return results

        sql("SELECT NULL LIKE '%', 'a' ~~ NULL, NULL NOT LIKE NULL, 'x' LIKE 'X'")
        sql("SELECT 'é雪' LIKE '__' IS TRUE, NOT 'é雪' LIKE '_', 'x' NOT LIKE 'y' AND false")
        sql("SELECT true = 'a' LIKE 'a', 'x' LIKE '{\"key\":\"x\"}'::jsonb ->> 'key'")
        sql("SELECT 1 LIKE '1'", '42883')
        sql("SELECT 'true' ~~ true", '42883')
        sql("SELECT 'a' LIKE '%' LIKE '%'", '42601')
        for text, pattern, code in [
            ('abc', '\\', '22025'), ('x', 'x\\', None), ('xy', 'x\\', '22025'),
            ('abc', 'x\\', None), ('', '\\', None), ('a', '%_\\', '22025'),
        ]:
            sql(f"SELECT '{text}' LIKE '{pattern}'", code)

        texts = ['', 'a', 'aaab', 'aβb', 'ABC', 'Äb', 'AβB', 'a\u0301', '雪𐐀', 'a_b', 'a%b', 'a\\b', 'a\nb']
        patterns = ['', '%', '_', '__', 'a_', '%b', '_%_', 'a%b', '%%%a%%_b', 'a%a%b',
                    r'a\_b', r'a\%b', r'a\\b', r'%\β_', r'\a%', '雪_', '%雪%']
        sql('CREATE TABLE probes (pos int, value varchar(16), pattern text)')
        cases = [(text, pattern) for text in texts for pattern in patterns]
        sql('INSERT INTO probes VALUES ' + ','.join(
            f"({i},'{text}','{pattern}')" for i, (text, pattern) in enumerate(cases)))
        sql('SELECT pos,value ~~ pattern,value LIKE pattern,value NOT LIKE pattern FROM probes ORDER BY pos')

        sql("SELECT NULL ILIKE '%', 'a' ILIKE NULL, NULL NOT ILIKE NULL, 'x' ILIKE 'X'")
        sql("SELECT NOT 'A' ILIKE 'a', 'É' NOT ILIKE 'é' IS TRUE, true = 'abc' ILIKE 'A%'")
        sql(r"SELECT 'A_b' ILIKE 'a\_B', 'a%b' NOT ILIKE 'A\%B', 'Ä雪' ILIKE 'Ä_'")
        sql("SELECT 'a' ILIKE '%' LIKE '%'", '42601')
        sql("SELECT 2 ILIKE '2'", '42883')
        sql("SELECT 'Axy' ILIKE 'a\\'", '22025')
        sql('SELECT pos,value ILIKE pattern,value NOT ILIKE pattern FROM probes ORDER BY pos')
        sql('CREATE TABLE user_fields (id int, name text, searchable boolean)')
        sql('CREATE TABLE user_custom_fields (user_id int, name varchar, value text)')
        sql("INSERT INTO user_fields VALUES (1,'Interests',true),(2,'Private',false)")
        sql("INSERT INTO user_custom_fields VALUES (1,'user_field_1','Garden plants'),"
            "(2,'user_field_1','Forestry'),(3,'user_field_2','Gardening'),"
            "(4,'user_field_1','kitchen GARDEN'),(5,'user_field_1',NULL)")
        fields = """SELECT user_custom_fields.user_id, user_fields.name, user_custom_fields.value
                    FROM user_custom_fields INNER JOIN user_fields
                    ON user_fields.id = REPLACE(user_custom_fields.name, 'user_field_', '')::INTEGER
                    AND user_fields.searchable IS TRUE WHERE user_id IN (NULL)
                    AND user_custom_fields.name LIKE 'user_field_%'
                    AND user_custom_fields.value ILIKE '%garden%'"""
        sql(fields)
        sql(fields.replace('(NULL)', '(1,2,3,4,5)') + ' ORDER BY user_id')
        for operator in ['LIKE', 'ILIKE', 'NOT ILIKE']:
            for binary in [False, True]:
                assert error_code(client.parse(f'SELECT $1 {operator} $2')) is None
                events = client.describe('S')
                assert events[0]['parameter_oids'] == [25, 25], events
                fmt = [int(binary)]
                args = ['é雪'.encode(), b'_%'] if operator == 'LIKE' else ['é雪ABC'.encode(), b'_%aBc']
                events += client.bind(args, fmt, fmt)
                events += client.describe('P')
                events += client.execute()
                assert error_code(events) is None, events
                results.append(('protocol', frames(events)))
                client.sync()

        sql('CREATE TABLE fields (topic_id int, name varchar(64))')
        sql("INSERT INTO fields VALUES (1,'other'),(1,'other'),(1,'slack_thread_id_a'),(1,NULL)")
        sql("CREATE UNIQUE INDEX bad ON fields (topic_id,name) WHERE name LIKE 'oth%'", '23505')
        sql("CREATE UNIQUE INDEX selected ON fields USING btree (topic_id,name) "
            "WHERE ((name)::text ~~ 'slack_thread_id_%'::text)")
        sql("INSERT INTO fields VALUES (2,'a'),(1,'slack_thread_id_a')", '23505')
        sql("INSERT INTO fields VALUES (1,'slack_thread_id'),(1,'slack_thread_id'),(1,NULL)")
        check_copy("2\tother\n3\tslackÄthread雪id!\n3\tslackÄthread雪id!\n", '23505')
        check_copy("2\tother\n3\tslackÄthread雪id!\n")
        sql("SELECT * FROM fields WHERE name LIKE 'slack_thread_id_%' ORDER BY topic_id,name")
    return results


def check():
    with tempfile.TemporaryDirectory(prefix='squeal-like-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = [observe(pg.port), observe(pg.port, restart=True)]
        finally:
            pg.kill()
        for layout, checkpoint in [('append', 1000), ('preallocated', 1)]:
            for restart, phase in enumerate(expected):
                server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                try:
                    actual = observe(server.port, restart=restart)
                finally:
                    server.kill()
                for left, right in zip(phase, actual, strict=True):
                    assert left == right, (left, right)
        return dict(comparisons=sum(map(len, expected)), layouts=2, upstream_pass_credit=0)


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
