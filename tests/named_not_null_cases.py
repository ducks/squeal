"""Named NOT NULL enforcement; catalog name metadata is qualified by storage tests."""
import socket
from extended_protocol_reference import Client
import copy_cases
from sequence_default_cases import success, failure

QUERIES = [
    'CREATE TABLE nnn_basic (id int CONSTRAINT required NOT NULL, label text DEFAULT \'seed\' CONSTRAINT label_required NOT NULL)',
    'INSERT INTO nnn_basic (id) VALUES (1)',
    'SELECT * FROM nnn_basic',
    'DROP TABLE nnn_basic',
    'CREATE TABLE nnn_repeat (a int CONSTRAINT same NOT NULL CONSTRAINT same NOT NULL, b int NOT NULL CONSTRAINT named_b NOT NULL, c int CONSTRAINT named_c NOT NULL NOT NULL)',
    'INSERT INTO nnn_repeat VALUES (1,2,3)',
    'SELECT * FROM nnn_repeat',
    'DROP TABLE nnn_repeat',
    'CREATE TABLE nnn_other_a (a int CONSTRAINT shared NOT NULL)',
    'CREATE TABLE nnn_other_b (a int CONSTRAINT shared NOT NULL)',
    'DROP TABLE nnn_other_a', 'DROP TABLE nnn_other_b',
    'CREATE TABLE "NNN.Table" ("ID.Column" int CONSTRAINT "Required.ID" NOT NULL)',
    'INSERT INTO "NNN.Table" VALUES (1)',
    'SELECT * FROM "NNN.Table"', 'DROP TABLE "NNN.Table"',
    'CREATE TABLE nnn_reverse (a int CONSTRAINT nnn_reverse_b_not_null NOT NULL, b int NOT NULL)',
    'DROP TABLE nnn_reverse',
    'CREATE TABLE nnn_reserved (a int CONSTRAINT nnn_global_a_not_null NOT NULL)',
    'CREATE TABLE nnn_global (a int NOT NULL)',
    'DROP TABLE nnn_reserved', 'DROP TABLE nnn_global',
    'CREATE TABLE nnn_keywords (a int CONSTRAINT "null" NOT NULL, b int CONSTRAINT "select" NOT NULL, c int CONSTRAINT between NOT NULL, d int CONSTRAINT bigint NOT NULL)',
    'INSERT INTO nnn_keywords VALUES (1,2,3,4)',
    'SELECT * FROM nnn_keywords', 'DROP TABLE nnn_keywords',
]

SCRIPTS = [
    'BEGIN; CREATE TABLE nnn_tx (id int CONSTRAINT required NOT NULL); ROLLBACK;\n'
    'CREATE TABLE nnn_tx (id int CONSTRAINT required NOT NULL);\n'
    'BEGIN; INSERT INTO nnn_tx VALUES (1); ROLLBACK; SELECT * FROM nnn_tx;\n'
    'BEGIN; DROP TABLE nnn_tx; ROLLBACK; INSERT INTO nnn_tx VALUES (2);\n'
    'SELECT * FROM nnn_tx; DROP TABLE nnn_tx;\n',
]


def check_protocol(reference_port, squeal_port):
    clients = [Client(reference_port), Client(squeal_port)]
    exact = errors = 0

    def query(sql):
        nonlocal exact
        results = [success(copy_cases.query(client, sql)) for client in clients]
        assert results[0] == results[1], (sql, results)
        exact += 1

    def error(sql, code):
        nonlocal errors
        results = [failure(copy_cases.query(client, sql)) for client in clients]
        assert results[0] == results[1] and results[0][0] == code, (sql, results)
        errors += 1

    def unchanged():
        query('SELECT COALESCE(id, NULL), COALESCE(label, NULL) FROM nnn_guard ORDER BY id')

    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        # Syntax error wording is not qualified; compare SQLSTATE separately.
        for name in ['null', 'select', 'default', 'constraint']:
            sql = f'CREATE TABLE nnn_keyword_failed (a int CONSTRAINT {name} NOT NULL)'
            results = [failure(copy_cases.query(client, sql)) for client in clients]
            assert results[0][0] == results[1][0] == '42601', (sql, results)
            query('CREATE TABLE nnn_keyword_failed (id int)')
            query('DROP TABLE nnn_keyword_failed')
        for sql, code in [
            ('CREATE TABLE nnn_failed (a int CONSTRAINT first NOT NULL CONSTRAINT second NOT NULL)', 'XX000'),
            ('CREATE TABLE nnn_failed (a int CONSTRAINT same NOT NULL, b int CONSTRAINT same NOT NULL)', '42710'),
            ('CREATE TABLE nnn_failed (a int NOT NULL, b int CONSTRAINT nnn_failed_a_not_null NOT NULL)', '23505'),
            ('CREATE TABLE nnn_failed (a int NULL CONSTRAINT required NOT NULL)', '42601'),
            ('CREATE TABLE nnn_failed (a int CONSTRAINT required NOT NULL NULL)', '42601'),
        ]:
            error(sql, code)
            # A failed declaration cannot leave a table or reserve its name.
            query('CREATE TABLE nnn_failed (id int)')
            query('DROP TABLE nnn_failed')

        query("CREATE TABLE nnn_guard (id int CONSTRAINT required_id NOT NULL, label text DEFAULT 'seed' CONSTRAINT required_label NOT NULL)")
        query('INSERT INTO nnn_guard (id) VALUES (1)')
        for sql in [
            'INSERT INTO nnn_guard VALUES (NULL, \'bad\')',
            'INSERT INTO nnn_guard VALUES (2, NULL)',
            "INSERT INTO nnn_guard VALUES (2, 'would insert'), (3, NULL)",
            'INSERT INTO nnn_guard DEFAULT VALUES',
        ]:
            error(sql, '23502')
            unchanged()

        results = []
        for client in clients:
            success(client.parse('INSERT INTO nnn_guard VALUES ($1,$2)', [23,25]))
            success(client.bind([b'2', None]))
            results.append(failure(client.execute()))
            ready = client.sync()
            assert ready[-1]['status'] == 'I', ready
        assert results[0] == results[1] and results[0][0] == '23502', results
        errors += 1
        unchanged()

        results = [failure(copy_cases.copy(client, 'nnn_guard', b'2\tvalid\n3\t\\N\n', chunk=3)) for client in clients]
        assert results[0] == results[1] and results[0][0] == '23502', results
        errors += 1
        unchanged()
        query('BEGIN')
        query("INSERT INTO nnn_guard VALUES (2,'transactional')")
        error('INSERT INTO nnn_guard VALUES (3,NULL)', '23502')
        error('SELECT 1', '25P02')
        query('ROLLBACK')
        unchanged()
        query('DROP TABLE nnn_guard')

        query('CREATE TABLE local_required (id int CONSTRAINT named NOT NULL NO INHERIT)')
        error('INSERT INTO local_required VALUES (NULL)', '23502')
        query('CREATE TABLE child_required () INHERITS(local_required)')
        query('INSERT INTO child_required VALUES (NULL)')
        query('DROP TABLE child_required')
        query('DROP TABLE local_required')

        # Explicit slice boundaries, not reference parity: PostgreSQL supports
        # some of these forms and truncates overlong identifiers with notices.
        for declaration in [
            'CONSTRAINT named NULL',
            'CONSTRAINT named DEFAULT 7',
            'CONSTRAINT named NOT NULL DEFERRABLE',
            'CONSTRAINT named NOT NULL NOT VALID',
            'CONSTRAINT "' + 'x' * 64 + '" NOT NULL',
            'CONSTRAINT "' + 'é' * 32 + '" NOT NULL',
        ]:
            sql = f'CREATE TABLE nnn_bounded (id int {declaration})'
            events = copy_cases.query(clients[1], sql)
            assert copy_cases.error_code(events) == '0A000', (sql, events)
            # The failed CREATE cannot leave a relation or constraint-name
            # reservation preventing a subsequent valid declaration.
            query('CREATE TABLE nnn_bounded (id int CONSTRAINT named NOT NULL)')
            query('INSERT INTO nnn_bounded VALUES (1)')
            query('DROP TABLE nnn_bounded')
    finally:
        for client in clients:
            client.close()
    print(f'{exact} named NOT NULL conversations matched exactly; {errors} failures matched SQLSTATE and primary message with write/COPY atomicity; 4 reserved-name failures matched SQLSTATE only. Unsupported declarations checked separately. Generated names require separate catalog/storage evidence; overlong explicit names are rejected, not truncated.')
