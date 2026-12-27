"""Compare ordinary dotted hosts and email lexemes with PostgreSQL 18.7."""
from contextlib import closing
from pathlib import Path
import tempfile

from array_cases import _conversation
from copy_cases import error_code, query
from extended_protocol_reference import Client
from search_path_reference import rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    observations = []
    with closing(Client(port)) as client:
        for text in [
            'example.org', 'Forum.Gardens.Example.COM', '2edge.com', 'a.b.co.uk',
            'forum-42.example.org.', 'news.example.org,example.org',
            'Send mail to Test.User@Example.com.', '123@example.org',
            'Try first_last@sub-domain.example.org now',
            'Contact person-2@forum.example.org or PERSON-2@FORUM.EXAMPLE.ORG!',
            'The growing gardens (Example.Gardens) and running@example.org',
            'user@a.co: more words', '123.4.example.com', '2026mail.example.com',
        ]:
            for config in ['simple', 'english']:
                sql = f"SELECT to_tsvector('{config}', '{text}')"
                events = query(client, sql)
                assert error_code(events) is None, (sql, events)
                observations.append((sql, rows(events)))
        sql = "SELECT to_tsvector('english', $1)"
        for target in (0, 1):
            observations.append(_conversation(client, sql, 25, b'Email name@Example.org', 0, target))
    return observations


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-search-addresses-') as tmp:
        base = Path(tmp)
        pg = reference(base)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        sq = Server(base / 'native', base)
        try:
            actual = observe(sq.port)
        finally:
            sq.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(expected), 'search address observations matched PostgreSQL')
