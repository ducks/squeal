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
    body = f'A second row of basil would give our community garden more shade this summer. Plot {nonce}. Café-style planters.'
    db = Server(target, work)
    try:
        query(db, 'CREATE TABLE squeal_probe (nonce text)')
        query(db, f"INSERT INTO squeal_probe VALUES ('{nonce}')")
        # The restored topic is already read, and the capture has no tags.
        query(db, "INSERT INTO tags (id,name,slug,created_at,updated_at,public_topic_count,staff_topic_count) "
                  "VALUES (1,'basil','basil',now(),now(),1,1)")
        query(db, "INSERT INTO topic_tags (id,topic_id,tag_id,created_at,updated_at) VALUES (1,10,1,now(),now())")
        query(db, "INSERT INTO category_tag_stats (id,category_id,tag_id,topic_count) VALUES (1,6,1,1)")
        query(db, "UPDATE topic_users SET last_read_post_number=1, notification_level=3 WHERE user_id=2 AND topic_id=10")
        query(db, "UPDATE topics SET updated_at=now() WHERE id=10")
        # Make an unchanged restored search row distinguishable from a successful refresh.
        query(db, "UPDATE user_search_data SET raw_data=NULL, search_data=NULL, version=0 WHERE user_id=2")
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
        author = query(db, "SELECT version,raw_data,search_data FROM user_search_data WHERE user_id=2")
        assert author == ("3|squeal_member synthetic capture member|"
                          "'capture':4B 'member':2A,5B 'squeal':1A 'synthetic':3B"), author
        search = query(db, "SELECT version,locale,private_message,raw_data,search_data "
                       f"FROM post_search_data WHERE post_id={int(post)}")
        version, locale, private, raw_text, vector = search.split('|')
        assert (version, locale, private) == ('5', 'en', 'f'), search
        assert body in raw_text, search
        assert "'grow':1A" in vector and "'captur':7B" in vector, vector
        assert "'basil':9C,14" in vector and "'summer':23" in vector, vector
        assert f"'{nonce}':25" in vector, vector
        assert "'café':27" in vector and "'café-styl':26" in vector, vector
        term = r"REGEXP_REPLACE(TO_TSQUERY('english', '''basil'':*ABCD')::text, '<->|<\d+>', '&', 'g')::tsquery"
        results = query(db, f"SELECT post_id,ts_rank_cd(search_data,{term},0|32) AS score "
                        f"FROM post_search_data WHERE search_data @@ {term} ORDER BY score DESC, post_id")
        assert f"{post}|0.23076923" in results.splitlines(), results
        positions = query(db, "SELECT search_data @@ 'second <-> row'::tsquery, "
                          "search_data @@ 'row <-> second'::tsquery, "
                          "search_data @@ to_tsquery('english', '''row of basil''') "
                          f"FROM post_search_data WHERE post_id={int(post)}")
        assert positions == 't|f|t', positions
        print('Verified phrase order and stop-word gaps after restart')
        print('Matched the recovered reply by tag and body with normalized score 0.23076923')
        print('Recovered refreshed member and weighted reply search rows')
        print('Recovered new and incremented reading times', first, second)
        print(f'Recovered post {post} by member {user} and topic counters after restart')
    finally:
        db.kill()


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='squeal-reply-') as temp:
        run(Path(sys.argv[1]), Path(temp))
