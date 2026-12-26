"""Compare COALESCE unique keys with PostgreSQL before and after Squeal restart."""
import json
import tempfile
from contextlib import closing
from pathlib import Path

from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    results = []
    with closing(NamedClient(port)) as client:
        def sql(statement, code=None):
            events = query(client, statement)
            assert error_code(events) == code, (statement, events)
            results.append((statement, code, rows(events)))

        if restarted:
            sql("SELECT 'categories_coalesce_name_idx'::regclass, 'categories_coalesce_lower_idx'::regclass")
            sql("INSERT INTO categories VALUES (-1,'Top','fresh')", '23505')
            sql("INSERT INTO categories VALUES (NULL,'Other','CoPiEd')", '23505')
            sql("INSERT INTO categories VALUES (9,'Top','copied')")
            sql("INSERT INTO scopes VALUES (7,NULL)", '23505')
            sql('SELECT * FROM categories ORDER BY parent_category_id,name,slug')
            return results

        sql('CREATE TABLE categories (parent_category_id integer, name varchar(50), slug varchar)')
        sql("INSERT INTO categories VALUES (NULL,'Top','Root'),(1,'Top','root')")
        sql("CREATE UNIQUE INDEX ON public.categories USING btree "
            "(COALESCE(parent_category_id, '-1'::integer), name)")
        sql("CREATE UNIQUE INDEX ON public.categories USING btree "
            "(COALESCE(parent_category_id, '-1'::integer), lower((slug)::text)) "
            "WHERE ((slug)::text <> ''::text)")
        sql("SELECT 'categories_coalesce_name_idx'::regclass, 'categories_coalesce_lower_idx'::regclass")
        sql("INSERT INTO categories VALUES (-1,'Top','elsewhere')", '23505')
        sql("INSERT INTO categories VALUES (-1,'Different','ROOT')", '23505')
        sql("INSERT INTO categories VALUES (NULL,'top',''),(-1,'Two',''),(NULL,'Three',NULL)")
        sql("INSERT INTO categories VALUES (NULL,NULL,''),(-1,NULL,''),(NULL,'Four',NULL)")
        sql("INSERT INTO categories VALUES (NULL,'Both','one'),(-1,'Both','two')", '23505')
        sql("INSERT INTO categories VALUES (-1,'Both','one')")
        sql('BEGIN')
        sql('DROP INDEX categories_coalesce_lower_idx')
        sql("INSERT INTO categories VALUES (NULL,'Extra','One')")
        sql('ROLLBACK')
        sql("INSERT INTO categories VALUES (NULL,'Extra','One')", '23505')

        bad = b'\\N\tNew\tcopied\n-1\tOther\tCOPIED\n'
        assert error_code(copy(client, 'categories', bad, chunk=1)) == '23505'
        good = b'-1\tNew\tcopied\n2\tNew\tcopied\n'
        assert error_code(copy(client, 'categories', good, chunk=1)) is None
        sql('SELECT * FROM categories ORDER BY parent_category_id,name,slug')

        sql('CREATE TABLE existing (parent_id int)')
        sql('INSERT INTO existing VALUES (NULL),(-1)')
        sql('CREATE UNIQUE INDEX bad ON existing (COALESCE(parent_id,-1))', '23505')
        sql("SELECT 'bad'::regclass", '42P01')
        sql('CREATE TABLE scopes (parent_id int, tag text)')
        sql('CREATE UNIQUE INDEX ON scopes (COALESCE(parent_id,7),tag) NULLS NOT DISTINCT')
        sql('INSERT INTO scopes VALUES (NULL,NULL),(-1,NULL)')
        sql('INSERT INTO scopes VALUES (7,NULL)', '23505')
        sql('CREATE TABLE pairs (a int, b int)')
        sql('CREATE UNIQUE INDEX ON pairs (COALESCE(a,-1),COALESCE(b,0))')
        sql("SELECT 'pairs_coalesce_coalesce1_idx'::regclass")
        sql('INSERT INTO pairs VALUES (NULL,NULL),(0,-1)')
        sql('INSERT INTO pairs VALUES (-1,0)', '23505')
        sql('INSERT INTO pairs VALUES (-1,NULL)', '23505')
        sql('SELECT * FROM pairs ORDER BY a,b')
    return results


def check():
    with tempfile.TemporaryDirectory(prefix='squeal-coalesce-') as temporary:
        base = Path(temporary)
        pg = reference(base)
        try:
            expected = observe(pg.port) + observe(pg.port, restarted=True)
        finally:
            pg.kill()
        for layout in ['append', 'preallocated']:
            for checkpoint in [1, 1000]:
                root = base / f'{layout}-{checkpoint}'
                actual = []
                for restarted in [False, True]:
                    server = Server(root, base, layout=layout, checkpoint=checkpoint)
                    try:
                        actual.extend(observe(server.port, restarted))
                    finally:
                        server.kill()
                for left, right in zip(expected, actual, strict=True):
                    assert left == right, (layout, checkpoint, left, right)
    return dict(comparisons=len(expected), restart_cases=4, upstream_pass_credit=0)


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
