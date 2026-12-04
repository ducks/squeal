"""Public/catalog relation qualification through normal SQL and wire clients."""
import socket
from extended_protocol_reference import Client

QUERIES = [
    'CREATE TABLE public.ns_rows (id int, label text)',
    "INSERT INTO ns_rows VALUES (1, 'one')",
    "INSERT INTO public.ns_rows VALUES (2, 'two')",
    'SELECT * FROM public.ns_rows ORDER BY id',
    'SELECT ns_rows.label FROM public.ns_rows ORDER BY ns_rows.id',
    'SELECT a.label, b.label FROM public.ns_rows AS a JOIN ns_rows AS b ON a.id = b.id ORDER BY a.id',
    'CREATE TABLE "public.ns_rows" (id int)',
    'INSERT INTO "public.ns_rows" VALUES (99)',
    'SELECT * FROM public."public.ns_rows"',
    'SELECT a.id, b.id FROM public.ns_rows AS a, "public.ns_rows" AS b ORDER BY a.id',
    'CREATE TABLE "public"."NsRows" (id int)',
    'INSERT INTO public."NsRows" VALUES (3)',
    'SELECT "NsRows".id FROM "public"."NsRows"',
    'SELECT typname FROM pg_catalog.pg_type WHERE oid IN (16, 23, 701) ORDER BY oid',
    'SELECT pg_type.typname FROM pg_catalog.pg_type WHERE oid = 23',
    'SELECT a.typname, b.typname FROM pg_catalog.pg_type AS a JOIN pg_type AS b ON a.oid = b.oid WHERE a.oid = 23',
    'SELECT rngtypid FROM pg_catalog.pg_range WHERE rngtypid = 0',
    'DROP TABLE public.ns_rows',
    'DROP TABLE public."public.ns_rows"',
    'DROP TABLE "NsRows"',
]

SCRIPTS = [
    'BEGIN; CREATE TABLE public.ns_rollback (id int); INSERT INTO ns_rollback VALUES (7); '
    'SELECT * FROM public.ns_rollback; ROLLBACK; '
    'CREATE TABLE ns_rollback (id int); SELECT * FROM public.ns_rollback; DROP TABLE public.ns_rollback;\n',
    'CREATE TABLE public.ns_commit (id int); BEGIN; INSERT INTO public.ns_commit VALUES (8); COMMIT; '
    'SELECT ns_commit.id FROM public.ns_commit; DROP TABLE ns_commit;\n',
]


def check_protocol(reference_port, squeal_port):
    cases = [
        ('INSERT INTO public.ns_protocol VALUES ($1)', [b'1'], []),
        ('INSERT INTO ns_protocol VALUES ($1)', [b'2'], []),
        ('SELECT COALESCE(id, 0) FROM public.ns_protocol WHERE id = $1', [b'1'], []),
        ('SELECT COALESCE(id, 0) FROM ns_protocol WHERE id = $1', [b'2'], [1]),
        ('SELECT COALESCE(a.id, 0), COALESCE(b.id, 0) FROM ns_protocol AS a JOIN public.ns_protocol AS b ON a.id = b.id ORDER BY a.id', [], []),
        ('SELECT COALESCE(typname, NULL) FROM pg_catalog.pg_type WHERE oid = $1', [b'701'], []),
    ]

    def observe(client, sql, values, results):
        client.events.clear()
        for step in [lambda: client.parse(sql), lambda: client.describe('S'),
                     lambda: client.bind(values, [], results), lambda: client.describe('P'),
                     lambda: client.execute()]:
            reply = step()
            assert reply[-1]['tag'] != 'E', (sql, reply)
        client.sync()
        return [(e['tag'], e['body_hex']) for e in client.events if e['direction'] == 'backend']

    clients = [Client(reference_port), Client(squeal_port)]
    try:
        for client in clients:
            client.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            client.send('Q', b'CREATE TABLE public.ns_protocol (id int)\0')
            assert not any(e['tag'] == 'E' for e in client.read_until({'Z'}))
        for case in cases:
            expected, actual = [observe(client, *case) for client in clients]
            assert actual == expected, (case, expected, actual)
        for client in clients:
            client.send('Q', b'DROP TABLE public.ns_protocol\0')
            assert not any(e['tag'] == 'E' for e in client.read_until({'Z'}))
    finally:
        for client in clients:
            client.close()
    print(f'{len(cases)} namespace protocol conversations matched exactly.')
