# Reference Discourse capture

011a captured on 2026-12-02 through `~/discourse/dv/dv`, in the new isolated
`squeal-capture-20261202` container (host port 3060). This is PostgreSQL reference
evidence, not a Discourse-on-Squeal pass. The upstream score remains 2/235.

## Measured baseline

| Component | Value |
| --- | --- |
| Discourse, clean image checkout | `4b36feff16f166c06a5a35a74b89cfdc001d8938` |
| Gemfile.lock SHA256 | `ada2da879a32de7000c2bd43954514dc900e4b71c463d86533b105017bdeaba8` |
| Ruby / Rails / pg | 4.0.9 / 8.1.4 / 1.7.0 |
| Client libpq / server PostgreSQL | 18.6 / 18.7 |
| PostgreSQL Debian package | `18.7-1.pgdg13+5` |
| Redis / Node / pnpm | 8.0.2 / 22.23.4 / 12.11.2 |
| Loaded plugins | none, confirmed through `Discourse.plugins` |
| Application database | `squeal_capture_development` |
| Tables / rows immediately after seed | 401 / 6,300 |

The image checkout intentionally differs from the host's current Discourse
checkout. Its installed dependencies and frontend belong to that revision. The
server was upgraded from 18.6 inside this container; the platform pg gem still
uses libpq 18.6. Apt also installed system libpq 19.0, which is not the gem's
observed client library. No existing application database was reset or migrated.
The selected dv container remained `boar-os`.

The fixture uses real User, Category and PostCreator APIs: two synthetic users,
two public categories with a topic and reply each, and a private category with
a topic and reply. Core migration seeds remain intact. Passwords and timestamps
are generated; IDs, counts and content markers are saved in the fixture manifest.
Persistent visitor read-only mode has Redis TTL -1. Sidekiq workers were disabled,
email disabled, and anonymous development impersonation explicitly disabled.

## Results and limits

- 50/50 anonymous HTTP checks passed: 36 public responses were 200 and 14
  restricted responses were 404. No private sentinels appeared in any response.
- Categories, latest, individual categories, topics and replies were requested
  as HTML, plus category/topic/post JSON. JSON checks assert actual fixture
  content. HTML checks establish status and absence of private content; this is
  not a browser-rendering or JavaScript interaction test.
- Eight connection traces contain 1,270 frontend Query messages and 293 distinct
  SQL texts. Query messages can contain multiple statements; these are not 1,270
  distinct statements. The inventory reports zero parser warnings.
- No Parse, Bind or ParameterDescription messages occurred in this capture.
  Consequently there are no bound parameter formats/OIDs to report here. All
  observed result fields use text format. Extended-query behavior remains covered
  by the separate adapter tests; this workload does not establish it.
- Observed result type OIDs: 16, 17, 18, 19, 20, 23, 24, 25, 26, 701, 869,
  1015, 1043, 1082, 1114 and 3802. This includes bytea, float8, inet, varchar
  arrays, varchar, date, timestamp and jsonb beyond Squeal's supported types.
- Catalog references include pg_class, pg_namespace, pg_proc, pg_range and
  pg_type. The command tags include three BEGIN/COMMIT pairs and two successful
  INSERTs into stylesheet_cache, for light and dark color definitions.

Cold means a fresh Rails process after seeding, followed by the first ordered
request pass. It does not mean empty Redis, no schema cache, fresh database
buffers, or independently cold requests. The second pass uses the same process.
The image's schema cache and migrated core metadata are part of this baseline.
Do not conclude that catalog queries absent here will never be needed.

The observer attaches before async connection polling and preserves traces on
graceful close. Startup messages are present, but full authentication coverage
is not claimed. Forked processes can append lifecycle events to inherited trace
sidecars. SQL timestamps and HTTP intervals are preserved, without claiming exact
per-request attribution. libpq's textual trace is not a lossless parameter codec;
the summary's lexical catalog/write matches require review against the raw SQL.

## Reproduction

Use an explicitly named, new dv environment. Do not run dv reset against another
project. Keep PostgreSQL and Redis running, stop its automatic Rails/Ember
services, and use the pinned image checkout with a completed frontend build.
Install PostgreSQL 18.7 and restart only this container's postgres service.
The initial image tag is mutable, so verify the checkout and versions above.

The following are commands inside that container, issued through
`dv run --name squeal-capture-20261202 -- ...`. Files are copied with `dv copy`.

```sh
createdb --template=template0 --locale=C --encoding=UTF8 squeal_capture_development
export RAILS_ENV=development DISCOURSE_DEV_DB=squeal_capture_development
export RAILS_DB=squeal_capture_test SKIP_TEST_DATABASE=1 LOAD_PLUGINS=0
export DISCOURSE_DEV_ALLOW_ANON_TO_IMPERSONATE=0
bundle exec rake db:migrate
SQUEAL_CAPTURE=1 bundle exec rails runner tmp/squeal-capture-scripts/seed.rb
psql -d postgres -c "ALTER DATABASE squeal_capture_development SET log_statement TO 'all'"

# Keep frontend dev server running separately until HTTP capture completes.
bin/dev --only ember

# Separate foreground process, with the same exported environment:
export SQUEAL_CAPTURE=1 SQUEAL_CAPTURE_DIR=/var/www/discourse/tmp/squeal_capture/trace
export UNICORN_SIDEKIQS=0 UNICORN_WORKERS=1 UNICORN_PORT=3000 UNICORN_BIND_ALL=1
export DISCOURSE_SKIP_CSS_WATCHER=1
bundle exec ruby -r ./tmp/squeal-capture-scripts/observe.rb bin/pitchfork -x

# Once Rails is listening, from another dv run:
python3 tmp/squeal-capture-scripts/requests.py \
  --base-url http://127.0.0.1:3000 \
  --manifest tmp/squeal_capture/fixture.json --output tmp/squeal_capture/http
```

Stop the exact capture Pitchfork monitor gracefully with SIGQUIT, verify process
exit, then copy artifacts. The observer must load after Bundler establishes the
gem path: setting RUBYOPT on `bundle exec` itself failed to resolve pg. That failed
launch log is preserved alongside the successful boot log.

Raw artifacts are ignored under `evidence/runs/20261202-discourse-capture/`:
fixture manifest, HTML/JSON bodies, request timestamps and hashes, boot/seed/
migration logs, flushed libpq traces, PostgreSQL SQL log and synthetic SQL dump.
The dump was taken after requests, so it contains the new stylesheet cache rows;
it is not an exact pre-request snapshot. The retained fixture manifest has
pre-request counts. A replay fixture must resolve that distinction explicitly.

```sh
nix-shell --run 'python3 scripts/discourse_capture/summarize.py \
  --trace-dir evidence/runs/20261202-discourse-capture/squeal_capture/trace \
  --http-summary evidence/runs/20261202-discourse-capture/squeal_capture/http/summary.json \
  --output evidence/runs/20261202-discourse-capture/inventory.json'
nix-shell --run 'make test lint'
nix-shell --run 'make test-sql test-wire test-extended-wire test-named-wire test-transactions test-storage lint'
```

The summarizer refuses to overwrite evidence. Its output is an inventory, not
an executable replay. The committed milestone keeps counts, hashes and runtime
metadata without publishing raw response bodies, password hashes or backend keys.
Validation passed: 98 Rust tests, six spec tests, 732 differential SQL statements,
the existing differential protocol cases, 14 simple-wire, 23 extended-wire,
18 named-wire, seven transaction and 22 storage checks, plus lint. The isolated
capture container was stopped through dv after saving the evidence.

## Next gate

011b must produce an explicit logical import/replay plan from this capture. The
401-table captured schema already exceeds Squeal's 128-table bound; revisit the
resource budget with evidence instead of silently dropping empty tables. Rank
missing catalog operations, data types and SQL from the original queries, then
implement bounded generic slices with independent reference tests. Preserve the
stylesheet writes. Actual Discourse boot, browsing and restart against Squeal
remain unqualified.

Follow-up: [snapshot audit and import plan](DISCOURSE-IMPORT.md). Plugins were
disabled at runtime, but plugin schema objects remain in this dump. This is not
a measured minimum core schema. The audit confirms 6,302 post-request rows and
the two additional stylesheet-cache rows relative to the seed manifest.
