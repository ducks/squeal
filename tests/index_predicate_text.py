"""Compare text-cast index predicates with PostgreSQL across Squeal restarts."""
import json
import tempfile
from pathlib import Path

from copy_cases import copy, error_code, query
from search_path_reference import NamedClient, rows
from storage import ROOT, Server
from transaction_timeout_reference import reference


def check():
    setup = [
        ('CREATE TABLE labels (id int, name varchar(24), note text, enabled bool)', None),
        ("INSERT INTO labels VALUES (1,'café','live',true),(1,NULL,'live',true),(1,'','',false)", None),
        ("CREATE INDEX ordinary ON labels (id) WHERE ((name)::text <> ''::text)", None),
        ("CREATE UNIQUE INDEX missing ON labels (id) WHERE unknown_name::text = 'x'::text", '42703'),
        ("CREATE UNIQUE INDEX collision ON labels (id) WHERE note::text = 'live'::text", '23505'),
        ("CREATE UNIQUE INDEX selected ON labels (id) WHERE enabled AND ((name)::text = 'café'::text)", None),
        ("CREATE UNIQUE INDEX notes ON labels (id) WHERE note::text = 'done'::text", None),
        ("CREATE UNIQUE INDEX empty_set ON labels (id) WHERE name::text = NULL::text", None),
        ("INSERT INTO labels VALUES (1,'café','other',true)", '23505'),
        ("INSERT INTO labels VALUES (1,'café','done',false),(1,'café',NULL,NULL)", None),
        ("INSERT INTO labels VALUES (1,'x','done',false)", '23505'),
        ("INSERT INTO labels VALUES (2,'café',NULL,true),(1,'café',NULL,true)", '23505'),
    ]
    copies = [
        ("2\tcafé\tother\tt\n1\tcafé\tdone\tf\n", '23505'),
        ("2\tcafé\tother\tt\n2\tcafé\tother\tf\n", None),
    ]
    after = [
        ("INSERT INTO labels VALUES (2,'café',NULL,true)", '23505'),
        ("INSERT INTO labels VALUES (1,NULL,'done',false)", '23505'),
        ("INSERT INTO labels VALUES (2,'CAFÉ','done',true)", None),
        ('SELECT * FROM labels ORDER BY id,name,note,enabled', None),
    ]

    def compare(clients, cases):
        for sql, code in cases:
            events = [query(client, sql) for client in clients]
            actual = [(error_code(result), rows(result)) for result in events]
            assert actual[0][0] == code and all(result == actual[0] for result in actual), (sql, actual)

    with tempfile.TemporaryDirectory(dir=ROOT / '.cache') as temporary:
        base = Path(temporary)
        pg = reference(base)
        pg_client = NamedClient(pg.port)
        layouts = [('append', 1000), ('preallocated', 1)]
        try:
            for phase in [setup, after]:
                servers = []
                clients = [pg_client]
                try:
                    for layout, checkpoint in layouts:
                        server = Server(base / layout, base, layout=layout, checkpoint=checkpoint)
                        servers.append(server)
                        clients.append(NamedClient(server.port))
                    compare(clients, phase)
                    if phase is setup:
                        for data, code in copies:
                            for client in clients:
                                result = copy(client, 'labels', data.encode(), chunk=1)
                                assert error_code(result) == code, result
                finally:
                    for client in clients[1:]:
                        client.close()
                    for server in servers:
                        server.kill()
        finally:
            pg_client.close()
            pg.kill()
    return dict(comparisons=len(setup) + len(after), copies=len(copies), restarts=len(layouts),
                upstream_pass_credit=0)


if __name__ == '__main__':
    print(json.dumps(check(), indent=2))
