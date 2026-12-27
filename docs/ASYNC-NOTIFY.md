# Transactional notifications

~~~sql
LISTEN updates;
BEGIN;
NOTIFY updates, 'ready';
SELECT pg_notify('updates', 'ready');
COMMIT;
UNLISTEN *;
~~~

This sends one event. Squeal coalesces identical channel and payload
pairs in a transaction and preserves first occurrence order. A NULL
payload means an empty string. LISTEN and UNLISTEN take effect at commit,
including for self-delivery. Savepoint rollback discards later changes
to subscriptions and messages. Aborted transactions deliver nothing.

Each database owns an in-memory listener registry. The server reserves
space in every matching listener queue before committing durable writes.
Only successful publication releases packets to the network. The sender
ID in NotificationResponse is the ID advertised in BackendKeyData.
Idle connections receive notifications while waiting for a frontend
message. The server finishes any partially read frame first.

## Limits

Channels use at most 63 UTF8 bytes and payloads at most 7999 bytes.
Each transaction can stage 256 commands after duplicate elimination.
Each of the server's 64 sessions can subscribe to 256 channels and
queue 256 deliveries. Exhaustion fails the transaction with SQLSTATE
54000. The queue usage function reports occupied delivery slots as a
fraction of that capacity. Its nonzero values reflect Squeal's bounded
queues and can differ from PostgreSQL's shared page accounting.

The database transaction lock serializes concurrent explicit
transactions. A writer may wait for a listener's transaction to finish.
Subscriptions and queued events expire on disconnect or process exit.
The two functions support standalone SELECT calls with literal or
parameter arguments. The pg_notify result has PostgreSQL void metadata.

## Verification

~~~sh
make lint test
cargo build --bin squeal
python3 tests/async_notify.py
python3 tests/set_config.py
~~~

The differential test compares real wire responses on two sessions,
including idle delivery without polling, the sender ID, self-delivery,
parameter inference, binary results, channel case and error codes.
A unit test fills a listener's queue and checks that a rejected commit
publishes neither its table nor its message to other listeners.

The unchanged PostgreSQL 18.7 async regression passed under pg_regress.
Its output matched expected/async.out byte for byte with SHA256 digest
`18334d08c210da6a8ec420994cadb184c14216cf0ccd018eb63b3a30e76b43fc`.
