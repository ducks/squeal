# Topic details and grouped links

The [Rails smoke test](../tests/discourse_latest.rb) checks the raw database
endpoint and requests the latest list, then each topic it contains.
The release build returned the following results on a disposable copy of
the restored development forum.

| Request | HTTP | Ordered IDs |
| --- | --- | --- |
| /latest.json | 200 | Topics 5, 10, 8 |
| /t/5.json | 200 | Post 6 |
| /t/10.json | 200 | Posts 12, 13 |
| /t/8.json | 200 | Posts 9, 10 |

The test verifies the topic ID on each post and checks that its cooked
HTML is nonempty. It checks a fixed fixture, so changes to the forum can
invalidate the expected IDs. This was an anonymous Rack run with updated
dependencies and plugins disabled. The [browser probe](BROWSER-TOPICS.md) subsequently verified anonymous
navigation. Original locks and authenticated requests remain unverified.

The [populated link test](../tests/topic_links.py) runs the full five-way
join separately. It verifies that hidden posts and restricted categories
are excluded, duplicate links share a group, MIN selects the lowest user
ID and COUNT breaks ties in click totals. Integer MIN preserves the
smallint, integer or bigint input type, skips NULLs and returns NULL when
no values contribute. The [MAX restrictions](INTEGER-MAX.md) also apply.

## Verification

In the project Nix shell with Rust 1.86 and PostgreSQL 18.7, run

```sh
make lint test test-topic-queries
make test-tag-visibility test-wire test-extended-wire test-named-wire
```

The final build passed 423 Rust tests (six ignored), 24 Python unit tests
and 55 wire tests. The topic probes matched 64 aggregate, 30 interval,
six random query, 22 recursive, 36 distinctness and ten link observations.
The recursive branch also passed all 2,074 statements in `make test-sql`.

For the Rails probe follow the [development setup](TAG-VISIBILITY.md#reproduction)
and run from the disposable Discourse checkout with isolated Redis and
the Squeal listener configured.

```sh
bundle exec ruby ~/dev/squeal/tests/discourse_latest.rb
```
