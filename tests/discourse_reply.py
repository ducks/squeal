"""Run from a disposable Discourse checkout with private Redis and browser dependencies."""
import os
from pathlib import Path
import secrets
import shutil
import subprocess
import sys
import tempfile

from storage import Server


def query(db, sql):
    result = db.query(sql)
    result.check_returncode()
    return result.stdout.strip()


def run(store, work):
    target = work / 'store'
    shutil.copytree(store, target)
    nonce = secrets.token_hex(12)
    body = f'A second row of basil would give our community garden more shade this summer. Plot {nonce}.'
    db = Server(target, work)
    try:
        query(db, 'CREATE TABLE squeal_probe (nonce text)')
        query(db, f"INSERT INTO squeal_probe VALUES ('{nonce}')")
        if query(db, "SELECT name FROM site_settings WHERE name='tagging_enabled'"):
            query(db, "UPDATE site_settings SET value='false' WHERE name='tagging_enabled'")
        else:
            query(db, "INSERT INTO site_settings (name,value,data_type,created_at,updated_at) "
                      "VALUES ('tagging_enabled','false',5,now(),now())")
        env = dict(os.environ, PGHOST='127.0.0.1', PGPORT=str(db.port), PGUSER='tester',
                   DISCOURSE_DB_HOST='127.0.0.1', DISCOURSE_DB_PORT=str(db.port),
                   DISCOURSE_DB_USERNAME='tester', DISCOURSE_DEV_DB='postgres',
                   RAILS_ENV='development', LOAD_PLUGINS='0',
                   DISCOURSE_DEV_ALLOW_ANON_TO_IMPERSONATE='0',
                   SQUEAL_PROBE_NONCE=nonce, SQUEAL_REPLY_BODY=body)
        command = ['bundle', 'exec', 'ruby', Path(__file__).resolve().with_name('discourse_browser.rb')]
        if env.get('DISCOURSE_ENV'):
            command.insert(0, env['DISCOURSE_ENV'])
        subprocess.run(command, env=env, check=True)
    finally:
        db.kill()

    db = Server(target, work)
    try:
        reply = query(db, "SELECT id,user_id,raw,char_length(cooked) FROM posts "
                      "WHERE topic_id=10 AND post_number=3")
        post, user, raw, size = reply.split('|')
        assert user == '2' and raw == body and int(size) > 0, reply
        counts = query(db, "SELECT posts_count,highest_post_number FROM topics WHERE id=10")
        assert counts == '3|3', counts
        timings = query(db, "SELECT post_number,msecs FROM post_timings "
                        "WHERE topic_id=10 AND user_id=2 AND post_number IN (1,2) ORDER BY post_number")
        first, second = timings.splitlines()
        assert first.startswith('1|') and int(first.split('|')[1]) > 0, timings
        assert second.startswith('2|') and int(second.split('|')[1]) > 5000, timings
        print('Recovered new and incremented reading times', first, second)
        print(f'Recovered post {post} by member {user} and topic counters after restart')
    finally:
        db.kill()


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-reply-') as temp:
        run(Path(sys.argv[1]), Path(temp))
