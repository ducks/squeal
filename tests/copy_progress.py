"""Compare COPY progress, statement trigger diagnostics and recovery."""
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from copy_directory import check
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port, data, restart=False):
    observations = []
    with closing(NamedClient(port)) as c:
        def run(sql, code=None):
            observations.append(check(c, sql, code))

        def capture(sql, events, code):
            assert error_code(events) == code, (sql, events)
            observations.append((sql, [e['command'] for e in events if e['tag'] == 'C'],
                                 [(e['fields']['S'], e['fields']['C'], e['fields']['M'])
                                  for e in events if e['tag'] in ('E', 'N')],
                                 events[-1]['status']))

        def load(sql, content, code=None):
            c.send('Q', (sql + '\0').encode())
            initial = c.read_until({'G', 'E'})
            assert initial[-1]['tag'] == 'G', (sql, initial)
            c.send('d', content)
            c.send('c')
            capture(sql, c.read_until({'Z'}), code)

        if not restart:
            run("CREATE TABLE parcels(id int, label text, weight int)")
            run("""CREATE FUNCTION report_load() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE summary record;
            BEGIN
              WITH details AS (
                SELECT relid::regclass::text AS target, command, type, bytes_total,
                       bytes_processed, tuples_processed, tuples_excluded, tuples_skipped
                  FROM pg_stat_progress_copy WHERE pid = pg_backend_pid())
              SELECT INTO summary to_jsonb(item) AS payload FROM details item;
              RAISE INFO 'transfer %', summary.payload::text;
              RETURN NEW;
            END;
            $$""")
            run('CREATE TRIGGER received AFTER INSERT ON parcels FOR EACH STATEMENT EXECUTE FUNCTION report_load()')
        run('SELECT count(*) FROM pg_stat_progress_copy')
        run("SELECT 'pg_stat_progress_copy'::regclass::oid")
        read = 'SELECT * FROM parcels ORDER BY id'
        if not restart:
            run('BEGIN')
        load('COPY parcels FROM STDIN', b'5\tfive\t8\n6\tsix\t2\n')
        load('COPY parcels FROM STDIN (ON_ERROR ignore) WHERE weight > 4',
             b'x\ta\t1\n7\tb\t2\n8\tc\t6\n')
        run("SET client_min_messages = warning")
        load("COPY parcels FROM STDIN (ON_ERROR ignore)", b"bad\tname\t0\n")
        run("RESET client_min_messages")
        load('COPY parcels FROM STDIN WHERE weight > 99', b'9\tz\t3\n')
        sql = f"COPY parcels FROM '{data}' WHERE weight < 10"
        capture(sql, query(c, sql), None)
        run(read)
        if not restart:
            run('SELECT count(*) FROM pg_stat_progress_copy')
            run('ROLLBACK')
        run(read)
        run('SELECT count(*) FROM pg_stat_progress_copy')
        if restart:
            run("DROP TRIGGER received ON parcels")
            run("DROP FUNCTION report_load()")
            run("""CREATE FUNCTION reject_load() RETURNS trigger LANGUAGE plpgsql AS $$
                    BEGIN RAISE EXCEPTION 'invalid batch'; END $$""")
            run("CREATE TRIGGER reject_batch AFTER INSERT ON parcels FOR EACH STATEMENT EXECUTE FUNCTION reject_load()")
            load('COPY parcels FROM STDIN', b'11\tfailed\t1\n', 'P0001')
            run(read)
            run("DROP TABLE parcels")
            run("DROP FUNCTION reject_load()")
    return observations


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-copy-progress-') as temp:
        base = Path(temp)
        source = base / 'data'
        source.mkdir()
        data = source / 'inventory'
        data.write_text('21\tnew\t7\n22\tretired\t12\n')
        pg = reference(base)
        try:
            expected = observe(pg.port, data) + observe(pg.port, data, True)
        finally:
            pg.kill()
        actual = []
        for restart in [False, True]:
            db = Server(base / 'store', base, extra=['--copy-from-dir', source])
            try:
                actual.extend(observe(db.port, data, restart))
            finally:
                db.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'COPY progress observations matched PostgreSQL')
