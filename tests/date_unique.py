"""Compare timestamp-to-date unique keys before and after Squeal restart."""
import json
import tempfile
from pathlib import Path

from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def observe(port, restarted=False):
    client = NamedClient(port)
    results = []

    def sql(statement, code=None):
        events = query(client, statement)
        assert error_code(events) == code, (statement, events)
        results.append(dict(sql=statement, sqlstate=code, rows=rows(events)))

    try:
        if restarted:
            sql("SELECT 'visits_board_id_actor_id_created_at_idx'::regclass")
            sql("INSERT INTO visits VALUES (1,2,'1999-12-31 12:00:00',7)", '23505')
            sql("INSERT INTO visits VALUES (1,2,'2000-01-02 12:00:00',7)", '23505')
            sql("INSERT INTO visits VALUES (1,2,'2000-01-02 12:00:00',8)")
            sql("INSERT INTO daily VALUES ('infinity')", '23505')
            sql('INSERT INTO daily VALUES (NULL)', '23505')
            sql('SELECT * FROM visits ORDER BY board_id,actor_id,created_at,action')
            return results

        sql('CREATE TABLE visits (board_id bigint, actor_id bigint, created_at timestamp, action int)')
        sql("INSERT INTO visits VALUES (1,2,'1999-12-31 23:59:59.999999',7),(1,2,'2000-01-01',7)")
        sql('CREATE UNIQUE INDEX ON public.visits USING btree '
            '(board_id, actor_id, ((created_at)::date)) WHERE (action = 7)')
        sql("SELECT 'visits_board_id_actor_id_created_at_idx'::regclass")
        sql("INSERT INTO visits VALUES (1,2,'1999-12-31',7)", '23505')
        sql("INSERT INTO visits VALUES (1,2,'2000-01-01 23:59:59.999999',7)", '23505')
        sql("INSERT INTO visits VALUES (1,3,'2000-01-01',7),(2,2,'2000-01-01',7)")
        sql("INSERT INTO visits VALUES (1,2,'2000-01-01',8),(1,2,'2000-01-01',NULL)")
        sql('INSERT INTO visits VALUES (1,2,NULL,7),(1,2,NULL,7)')
        sql('BEGIN')
        sql('DROP INDEX visits_board_id_actor_id_created_at_idx')
        sql("INSERT INTO visits VALUES (1,2,'2000-01-01',7)")
        sql('ROLLBACK')
        sql("INSERT INTO visits VALUES (1,2,'2000-01-01',7)", '23505')
        bad = b'1\t2\t2000-01-02\t7\n1\t2\t2000-01-02 18:00:00\t7\n'
        assert error_code(copy(client, 'visits', bad, chunk=1)) == '23505'
        good = b'1\t2\t2000-01-02\t7\n1\t2\t2000-01-02 18:00:00\t8\n'
        assert error_code(copy(client, 'visits', good, chunk=1)) is None
        sql('SELECT * FROM visits ORDER BY board_id,actor_id,created_at,action')

        sql('CREATE TABLE daily (ts timestamp)')
        sql("INSERT INTO daily VALUES ('-infinity'),('infinity'),(NULL)")
        sql('CREATE UNIQUE INDEX ON daily (((ts)::date)) NULLS NOT DISTINCT')
        sql("SELECT 'daily_ts_idx'::regclass")
        sql("INSERT INTO daily VALUES ('-infinity')", '23505')
        sql("INSERT INTO daily VALUES ('infinity')", '23505')
        sql('INSERT INTO daily VALUES (NULL)', '23505')
        sql("INSERT INTO daily VALUES ('1969-12-31 23:59:59.999999'),('1970-01-01')")
        sql("INSERT INTO daily VALUES ('1969-12-31 12:00:00')", '23505')
        sql('SELECT ts FROM daily ORDER BY ts')
        sql('CREATE TABLE existing (ts timestamp)')
        sql("INSERT INTO existing VALUES ('2000-02-29'),('2000-02-29 12:00:00')")
        sql('CREATE UNIQUE INDEX bad ON existing (((ts)::date))', '23505')
        sql("SELECT 'bad'::regclass", '42P01')
        sql('CREATE TABLE zoned (ts timestamptz)')
        sql('CREATE UNIQUE INDEX bad ON zoned (((ts)::date))', '42P17')
        sql("SELECT 'bad'::regclass", '42P01')
    finally:
        client.close()
    return results


def check():
    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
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
                    sq = Server(root, base, layout=layout, checkpoint=checkpoint)
                    try:
                        actual.extend(observe(sq.port, restarted))
                    finally:
                        sq.kill()
                for left, right in zip(expected, actual, strict=True):
                    assert left == right, (layout, checkpoint, left, right)
    return dict(comparisons=len(expected), restart_cases=4, upstream_pass_credit=0, cases=expected)


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
