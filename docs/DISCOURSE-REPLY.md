# Authenticated Discourse development probe

Use a disposable copy of the stopped synthetic store and a private Redis.
Follow the [browser setup](BROWSER-TOPICS.md#reproduction) with the same
development checkout, newer frontend and plugins disabled. The application
runs on loopback. No real account, email delivery or impersonation is used.

## Result and reproduction

Chromium submitted the normal password form as squeal_member (user 2).
POST /session and POST /posts returned 200. Post 17 appeared as post
number 3 in topic 10 and rendered again after reload. After killing and
reopening Squeal, the test read back the unique raw body, member ID,
nonempty cooked HTML, posts_count 3 and highest_post_number 3.
The original 401-table store stays unchanged.

Run from Squeal with the pinned PostgreSQL reference available.

```sh
make lint test test-login-queries test-row-mutations test-browser-queries
make test-sql test-transactions test-extended-wire test-named-wire test-storage
```

The run matched 64 login and write observations against PostgreSQL 18.7
and 2,078 differential statements. Both WAL layouts passed 50 UPDATE and
62 DELETE observations each. All 203 storage tests passed.

Use the same Discourse revisions and browser dependencies as the anonymous
test. Provide the installed frontend dependencies for pretty-text,
pretty-text-processor and discourse-markdown-it too, including xss.
From the disposable checkout, generate Rails' development schema cache
against a disposable PostgreSQL 18.7 restore of the **same** fixture with
hstore, pg_trgm, unaccent and vector installed. Set PGPORT to that server
and use the tester role and postgres database from the reference harness.

```sh
bundle exec ruby -ractive_record -e '
  ActiveRecord::Base.establish_connection(adapter: "postgresql", database: "postgres",
    host: "127.0.0.1", port: ENV.fetch("PGPORT"), username: "tester")
  ActiveRecord::Base.connection_pool.schema_cache.dump_to("db/schema_cache.yml")'
```

Stop the reference before running the browser. Set the development Redis,
message bus, Node, Chromium and UNICORN_PORT variables as in the browser
setup. DISCOURSE_ENV optionally names a wrapper executable for bundle.
Pass the path to the stopped, freshly restored Squeal store.

```sh
SQUEAL_SCREENSHOTS=/tmp/squeal-reply python3 ~/dev/squeal/tests/discourse_reply.py "$STORE"
```

The harness copies the store, starts its own Squeal listener, verifies
a random database marker in Rails and sets a temporary password for the
synthetic member. Screenshots and the successful run log are local in
`evidence/runs/20261227-browser-reply/`.

## SQL exercised by the member session

- The screened address lookup uses inet containment including equality
  (`<<=`) and masklen. IPv4 and IPv6 families are separate.
- Session cleanup uses DELETE with an uncorrelated IN subquery, ORDER BY
  and OFFSET. UPDATE also supports membership subqueries in WHERE.
  The inner query reads the pre-statement rows on each execution.
- Recent activity compares a date to an ISO timestamp string. The date
  input routine validates the clock and retains the calendar date.
- Badge queries use timestamp MIN and MAX and boolean BOOL_OR. The
  category permission query measures text with length.
- Topic tracking uses timestamp subtraction and interval multiplication
  by a smallint or integer. Scaling supports elapsed time without calendar
  months or days. Timestamp subtraction rejects calendar months.
- Draft lookup uses independent WITH queries followed by a list of scalar
  column reads. Each input yields one row, NULLs when empty and SQLSTATE
  21000 for multiple rows. General CTEs and correlated subqueries remain open.
- Draft counters use single-row INSERT with ON CONFLICT DO NOTHING or
  a matching primary or unique column key and DO UPDATE SET with optional
  WHERE and RETURNING. This slice covers simple queries without EXCLUDED.
- Rails nested transactions use [savepoints](TRANSACTIONS.md). The
  composer also needs more than 256 projection columns, now capped at 512.

## Limitations

Live index discovery needs ARRAY subqueries, generate_subscripts and
pg_get_indexdef. The schema cache supplies metadata for this run.
The standalone cache generator warned that it mapped embeddings to
String. This path does not test vector operations.

Tagging is off because signed-in tag lists require correlated JSON
aggregation. The harness calls Discourse's SearchIndexer.disable because
user custom field matching and full-text indexing remain unsupported.
Search results will not reflect the new reply.

Private message tracking (correlated ARRAY) and reading time updates
(UPDATE FROM) returned HTTP 500. The test reports these and dismisses
the tracking dialog. It also reports the missing fixture icon, blocked
development font and unavailable letter avatars when encountered.
Other browser errors fail the test. This is a development write probe
with plugins off. Background jobs and production operation remain open.
