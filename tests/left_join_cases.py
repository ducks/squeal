"""LEFT JOIN semantics compared with independent pinned PostgreSQL."""

from extended_protocol_reference import Client

QUERIES = [
    'CREATE TABLE outer_left (id int, label text)',
    'CREATE TABLE outer_right (id bigint, flag bool, label text)',
    'CREATE TABLE outer_empty (id bigint, flag bool, label text)',
    "INSERT INTO outer_left VALUES (1, 'one'), (2, 'two'), (3, 'three'), (NULL, 'null'), (2, 'duplicate')",
    "INSERT INTO outer_right VALUES (1, false, 'filtered'), (2, true, 'a'), (2, false, 'b'), (NULL, true, 'null'), (4, true, 'right only')",
    'SELECT a.id, b.id, b.flag, b.label FROM outer_left AS a LEFT JOIN outer_right AS b ON a.id = b.id ORDER BY a.id, a.label, b.label',
    'SELECT a.id, b.id, b.flag FROM outer_left AS a LEFT OUTER JOIN outer_right AS b ON a.id = b.id ORDER BY a.id, a.label, b.label',
    'SELECT a.id, b.label FROM outer_left AS a LEFT JOIN outer_right AS b ON a.id = b.id AND b.flag ORDER BY a.id, a.label, b.label',
    'SELECT a.id, b.label FROM outer_left AS a LEFT JOIN outer_right AS b ON a.id = b.id WHERE b.flag ORDER BY a.id, a.label, b.label',
    'SELECT a.id, b.label FROM outer_left AS a LEFT JOIN outer_right AS b ON a.id = b.id WHERE b.id IS NULL ORDER BY a.id, a.label',
    'SELECT * FROM outer_left AS a LEFT JOIN outer_right AS b ON false ORDER BY a.id, a.label',
    'SELECT * FROM outer_left AS a LEFT JOIN outer_right AS b ON NULL ORDER BY a.id, a.label',
    'SELECT a.id, b.id FROM outer_left AS a LEFT JOIN outer_right AS b ON true ORDER BY a.id, a.label, b.id, b.label LIMIT 8 OFFSET 2',
    'SELECT a.id, COALESCE(b.label, a.label) FROM outer_left AS a LEFT JOIN outer_right AS b ON a.id = b.id ORDER BY a.id, a.label, b.label',
    'SELECT DISTINCT a.id, b.flag FROM outer_left AS a LEFT JOIN outer_right AS b ON a.id = b.id ORDER BY 1, 2',
    'SELECT b.*, a.* FROM outer_left AS a LEFT JOIN outer_empty AS b ON a.id = b.id ORDER BY a.id, a.label',
    'SELECT * FROM outer_empty AS a LEFT JOIN outer_right AS b ON a.id = b.id',
    'SELECT * FROM outer_empty AS a LEFT JOIN outer_empty AS b ON false',
    'SELECT a.id, b.label FROM outer_left AS a LEFT JOIN outer_right AS b ON a.id IS NULL AND b.id IS NULL ORDER BY a.id, a.label',
    'SELECT a.id, b.label FROM outer_left AS a LEFT JOIN outer_right AS b ON a.id IN (b.id, 3) ORDER BY a.id, a.label, b.label',
    'SELECT a.id, b.id, c.id FROM outer_left AS a LEFT JOIN outer_empty AS b ON a.id = b.id LEFT JOIN outer_right AS c ON b.id IS NULL AND c.id = a.id ORDER BY a.id, a.label, c.label',
    'SELECT a.id, b.id, c.id FROM outer_left AS a LEFT JOIN outer_right AS b ON a.id = b.id INNER JOIN outer_right AS c ON b.id = c.id ORDER BY a.id, a.label, b.label, c.label',
    'SELECT a.id, b.id, c.id FROM outer_left AS a JOIN outer_right AS b ON a.id = b.id LEFT JOIN outer_empty AS c ON b.id = c.id ORDER BY a.id, a.label, b.label',
    'SELECT a.id, b.id, c.id FROM outer_right AS c, outer_left AS a LEFT JOIN outer_empty AS b ON a.id = b.id WHERE a.id = c.id ORDER BY a.id, a.label, c.label',
    'SELECT * FROM outer_left AS a LEFT JOIN outer_empty AS b ON missing = b.id',
    'SELECT * FROM outer_left AS a LEFT JOIN outer_empty AS b ON 1',
    'SELECT id FROM outer_left AS a LEFT JOIN outer_empty AS b ON true',
    'SELECT * FROM outer_left AS a LEFT JOIN outer_empty AS a ON true',
    'SELECT * FROM outer_right AS c, outer_left AS a LEFT JOIN outer_empty AS b ON c.id = b.id',
    'SELECT * FROM outer_left AS a LEFT JOIN outer_empty AS b ON a.label::int = b.id LIMIT 0',
    'DROP TABLE outer_left',
    'DROP TABLE outer_right',
    'DROP TABLE outer_empty',
]

SCRIPTS = [
    '''CREATE TABLE outer_tx_left (id int);
CREATE TABLE outer_tx_right (id int, label text);
INSERT INTO outer_tx_left VALUES (1), (2);
INSERT INTO outer_tx_right VALUES (1, 'bad');
BEGIN;
INSERT INTO outer_tx_left VALUES (3);
SELECT a.id, b.label FROM outer_tx_left AS a LEFT JOIN outer_tx_right AS b ON a.id = b.label::int;
COMMIT;
SELECT a.id, b.id FROM outer_tx_left AS a LEFT JOIN outer_tx_right AS b ON a.id = b.id ORDER BY a.id;
DROP TABLE outer_tx_left;
DROP TABLE outer_tx_right;
''',
    '\\t off\n'
    'CREATE TABLE outer_header_left (id int);\n'
    'CREATE TABLE outer_header_right (big bigint, flag bool, label text);\n'
    'INSERT INTO outer_header_left VALUES (1);\n'
    'SELECT * FROM outer_header_left LEFT JOIN outer_header_right ON true;\n'
    'DROP TABLE outer_header_left;\n'
    'DROP TABLE outer_header_right;\n',
]


def check_protocol(reference_port, squeal_port):
    def observe(port, populated, parameter):
        client = Client(port)
        try:
            def query(sql):
                client.send('Q', sql.encode() + b'\0')
                result = client.read_until({'Z'})
                assert not any(e['tag'] == 'E' for e in result), result

            query('CREATE TABLE outer_protocol_left (id int)')
            query('CREATE TABLE outer_protocol_right (id bigint, flag bool, label text)')
            query('INSERT INTO outer_protocol_left VALUES (1), (2)')
            if populated:
                query("INSERT INTO outer_protocol_right VALUES (1, true, 'match'), (1, false, 'duplicate')")
            client.events.clear()
            sql = ('SELECT a.id::bigint AS left_id, COALESCE(b.id, NULL) AS right_id, '
                   'NOT b.flag AS flag, COALESCE(b.label, NULL) AS label '
                   'FROM outer_protocol_left AS a LEFT JOIN outer_protocol_right AS b '
                   'ON a.id = b.id AND b.id = $1 ORDER BY a.id, b.label')
            for step in [lambda: client.parse(sql), lambda: client.describe('S'),
                         lambda: client.bind([parameter]), lambda: client.describe('P'),
                         lambda: client.execute()]:
                result = step()
                assert result[-1]['tag'] != 'E', result
            client.sync()
            result = [(e['tag'], e['body_hex']) for e in client.events
                      if e['direction'] == 'backend']
            query('DROP TABLE outer_protocol_left')
            query('DROP TABLE outer_protocol_right')
            return result
        finally:
            client.close()

    for populated, parameter in [(False, b'1'), (True, b'1'), (True, b'2'), (True, None)]:
        expected = observe(reference_port, populated, parameter)
        actual = observe(squeal_port, populated, parameter)
        if actual != expected:
            raise AssertionError(f'LEFT JOIN protocol: {populated}, {parameter!r}\n'
                                 f'PostgreSQL: {expected!r}\nSqueal: {actual!r}')
    print('4 LEFT JOIN protocol conversations matched metadata, inferred types and rows exactly.')
