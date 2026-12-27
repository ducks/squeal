# Browsing the restored forum

The post-20261227 build served the development Discourse frontend through
Puma on loopback. Chromium loaded /latest and clicked each topic title,
checking the destination ID and the rendered text of every post.

| Topic | Rendered post IDs |
| --- | --- |
| 5 | 6 |
| 10 | 12, 13 |
| 8 | 9, 10 |

The first HTML request also wrote stylesheet cache row 9, with 1,212,650
CSS characters and 2,526,783 source map characters. This exercises writes
during anonymous browsing. A database configured to reject writes has
not been tested.

## Differences from the source release

- [Four MiB simple query frames](WIRE-PROTOCOL.md#simple-query-frame-boundary)
  accept the 3,740,856-byte stylesheet INSERT.
- [INSERT RETURNING](INSERT-RETURNING.md) returns generated IDs to Rails.
- [Parenthesized UNION inputs](UNION.md#parenthesized-arms) apply each
  flag lookup's local LIMIT before deduplication.
- [Scalar lower](LOWER-ORDINARY-KEYS.md#scalar-expressions) orders theme names.

## Reproduction

From Squeal in the project Nix shell with Rust 1.86 and PostgreSQL 18.7:

```sh
make lint test test-browser-queries test-extended-wire test-named-wire
cargo build --release --bin squeal
```

Use the [development setup](TAG-VISIBILITY.md#reproduction) with a fresh
copy of the synthetic store, disposable Redis and a disposable Discourse
checkout. This run used Discourse 4b36feff16f with plugins disabled and
the installed dependencies and prebuilt frontend from the development
checkout at 1ba0d19590d. Place its dist directory under frontend/discourse.
Keep PGPORT and DISCOURSE_DB_PORT set to the same Squeal listener.
Choose an unused loopback port for UNICORN_PORT so Discourse generates
asset URLs for the Puma listener.

Run from the development checkout with Node on PATH, Playwright available
on NODE_PATH, and CHROMIUM set to the Chromium executable. The probe used
Playwright 1.64 and Chromium 158. SQUEAL_SCREENSHOTS is optional.

```sh
UNICORN_PORT=38765 SQUEAL_SCREENSHOTS=/tmp/squeal-browser \
  bundle exec ruby ~/dev/squeal/tests/discourse_browser.rb
```

The [Ruby harness](../tests/discourse_browser.rb) checks the raw PG endpoint,
starts Puma, runs the [browser test](../tests/discourse_browser.cjs) and
verifies a new stylesheet ID with nonempty CSS and a source map. Use a
fresh database copy on each run. The test blocks off-origin requests and
service workers. The SQL dump references an optimized 32x32 site icon
whose file is absent. The probe reports that specific upload's 404 and
fails on other HTTP errors. Original dependency locks, plugins, logged-in
flows and production deployment remain unverified.

## Regression coverage

The browser build matched PostgreSQL on 2,074 differential statements.
The focused suites covered 18 INSERT RETURNING cases, 79 UNION cases and
15 lower() cases. All 56 wire checks passed.
