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
The same restart recovered a new reading time of 1,001 ms on post
number 1 and an increase from 5,000 to 6,001 ms on number 2. These
are observed durations. The test checks for positive changes, since
the exact increments depend on browser timing. The original 401-table
store stays unchanged.

Run from Squeal with the pinned PostgreSQL reference available.

```sh
make lint test test-topic-ranking test-query-match test-index-catalog test-login-queries test-search-tags test-row-mutations test-browser-queries
python3 tests/correlated_arrays.py
make test-sql test-transactions test-extended-wire test-named-wire test-storage
```

The integrated checks matched 100 login and write observations and 39
correlated ARRAY observations against PostgreSQL 18.7. Both WAL layouts
passed 80 UPDATE and 62 DELETE observations each. The integrated
build passed 2,086 differential statements. The initial reply build
passed all 203 storage tests.

Use the same Discourse revisions and browser dependencies as the anonymous
test. Provide the installed frontend dependencies for pretty-text,
pretty-text-processor and discourse-markdown-it too, including xss.
Use a checkout without a db/schema_cache dump. The harness checks
[all four user email indexes](INDEX-CATALOG.md#live-index-definitions)
through the adapter before signing in. No reference server is required
for the browser run.

Set the development Redis,
message bus, Node, Chromium and UNICORN_PORT variables as in the browser
setup. DISCOURSE_ENV optionally names a wrapper executable for bundle.
Pass the path to the stopped, freshly restored Squeal store.

```sh
SQUEAL_SCREENSHOTS=/tmp/squeal-reply python3 ~/dev/squeal/tests/discourse_reply.py "$STORE"
```

The harness copies the store, starts its own Squeal listener, verifies
a random database marker in Rails and sets a temporary password for the
synthetic member. Screenshots and the successful run log are local in
`evidence/runs/20261227-search-text/`.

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
  21000 for multiple rows. General CTEs remain open.
- Draft counters use single-row INSERT with ON CONFLICT DO NOTHING or
  a matching primary or unique column key and DO UPDATE SET with optional
  WHERE and RETURNING. Search upserts use [EXCLUDED](INSERT-SELECT-SOURCE.md#proposed-rows-in-conflict-updates) in simple queries.
- Rails nested transactions use [savepoints](TRANSACTIONS.md). The
  composer also needs more than 256 projection columns, now capped at 512.

## Reading state

The private message request combines new and unread topics. Both arms
project group IDs with [correlated arrays](CORRELATED-ARRAYS.md). The
unread filter includes a [timestamp with a UTC suffix](TIMESTAMP.md).

Reading times use [UPDATE FROM](UPDATE.md) with a derived batch of
timings, a [millisecond cap](TIMING-POWER.md) and RETURNING to identify
previously read posts. The same request updates the topic read position
and [inserts group receipts from a join](INSERT-SELECT-SOURCE.md).
The fixture exercises the empty group selection. The SQL comparisons
also cover nonempty groups.

## Signed-in tags and indexing

The capture has no tags. In the disposable copy the harness adds basil
to topic 10 and marks it unread and watched for member 2. It checks the tag
ID in TopicTrackingState.report and the visible tag on the signed-in
latest page. This exercises the [correlated JSON aggregate](SIGNED-IN-TAGS.md) over the union
of new and unread topics.

The harness clears the existing member vector and resets its version
before login. Discourse reads [custom fields](SEARCH-FIELDS.md) and
builds [weighted vectors](SEARCH-VECTOR.md) for the member and reply.
After the browser reload, the harness drains deferred work before killing
Squeal. It checks the refreshed member vector and the new post index
after restart, including weights for the title, category, tag and body.
The recovered reply has basil at positions 9C and 14, with the unique
plot identifier at position 25.

From the logged-in page, Chromium requests
`/search/query.json?term=squea&type_filter=user` and verifies the
response includes squeal_member with ID 2. After restart the probe
searches the stored vectors directly with the Discourse prefix and
weight expression. It finds post 17 with a normalized score of
0.23076923 for basil.

The [grouped topic search](TOPIC-RANKING.md) checks garden results in
order, then looks for shade in the newly posted text. Chromium checks
[unordered and quoted searches](DISCOURSE-PHRASES.md) for the same
words. It opens the results page for "second row", checks the excerpt,
follows the link to post number 3 on topic 10 and verifies the reply body.
After restart it also checks word order and the gap left by "of".

## Limitations

The harness verifies the Rails connection before reading the stylesheet
because the browser can exceed Squeal’s 30-second idle socket deadline.
The probe includes an accented compound, Café-style, in the reply and
checks a signed-in search for it.
See [query limits](QUERY-MATCH.md) for supported search syntax.

The probe requires both tracking endpoints to return HTTP 200.
It reports the missing fixture icon, blocked development font and unavailable letter avatars when encountered.
Other browser errors fail the test. This is a development write probe
with plugins off. Background jobs and production operation remain open.
