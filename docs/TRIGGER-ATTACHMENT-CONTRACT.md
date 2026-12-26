# Trigger attachments from the Discourse capture

The PostgreSQL 18.7 probe ran 81 SQL and COPY observations. It executed all
eight function definitions and five trigger declarations unchanged from the
captured dump. The tables contain only the relevant columns, with their
original types, nullability and pageview source default. The probe seeds
pre-attachment rows to expose UPDATE OF semantics. It does not replay the
full schema or run Squeal. These results give no native or upstream pass credit.

## Firing and errors

All five are enabled BEFORE INSERT OR UPDATE OF triggers with row scope
(`tgtype = 23`, `tgenabled = O`). The four guards raise P0001 for any
non-NULL value in their target column.

| Table | Target | Non-NULL input tested |
| --- | --- | --- |
| category_settings | require_reply_approval | false |
| category_settings | require_topic_approval | true |
| discourse_rss_polling_rss_feeds | author | empty string |
| topic_timers | topic_id | 0 |

An UPDATE targeting only id leaves existing guarded values alone. Assigning a
guarded column to itself fires its trigger. Setting it to NULL succeeds. The
probe checks the exact exception message from each guard on self-assignment,
multi-row INSERT and one-byte-fragmented COPY. The failing second row undoes
the first row of the same command. With both approval fields set, the reply
guard raises first. A transaction stays failed with 25P02 until rollback,
which also removes earlier successful writes.

## Pageview suppression

| NEW.source | WHEN | Outcome |
| --- | --- | --- |
| 1 | true | RETURN NULL suppresses the row before NOT NULL checks |
| 2, including the default | true | RETURN NEW retains the row |
| 3 | false | The row bypasses the function |
| NULL | unknown | The source NOT NULL constraint rejects the statement with 23502 |

A mixed INSERT reports `INSERT 0 2` and mixed COPY reports `COPY 2`.
Updating source to 1 reports `UPDATE 0` and preserves the old row. An id-only
update of a pre-existing source-1 row reports `UPDATE 1`.

A prepared write created before attachment observes the new trigger. A
transactional replacement that always returns NULL distinguishes source 2
from 3, which otherwise produce the same retained-row outcome. Rolling back
restores the original behavior. The probe also verifies CREATE and DROP
TRIGGER rollback, duplicate attachment error 42710 and DROP FUNCTION
dependency error 2BP01.

## Native boundary

The existing [function registry](TRIGGER-FUNCTIONS.md) and
[body interpreter](NATIVE-TRIGGER-BODY.md) still need durable attachment
metadata, typed NEW binding, UPDATE OF targeting, and callbacks before row
constraints and index staging. Skipped rows must leave no index entries.
UPDATE execution, prepared-plan invalidation, crash recovery and malformed
attachment state need separate native tests. The earlier
[generic contract](FUNCTION-TRIGGER-CONTRACT.md) covers ordering independent
of declaration order and sequence side effects.

## Reproduction

Run from the repository root after building the pinned reference. The probe
verifies the dump digest and checks the reference manifest against upstream.toml
and the installed postgres and initdb binaries. Use `--dump` to point a
worktree at the same capture. The JSON contains all wire events.

```sh
nix-shell --run 'make check && python3 -m unittest discover -s tests -p test_specs.py'
nix-shell --run 'python3 tests/trigger_attachment_reference.py --dump evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql > .cache/trigger-attachment-reference.json'
```

The isolated worktree run used
`--dump /home/ducks/dev/squeal/evidence/runs/20261202-discourse-capture/squeal_capture/fixture.sql`.
All six spec tests and the spec validator passed.
