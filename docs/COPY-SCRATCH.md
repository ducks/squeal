# CSV scratch files

Squeal denies server file writes by default. For a trusted local session,
use `--copy-scratch-dir /absolute/directory` with a dedicated directory
separate from the read-only import directory. Every connected session
shares this access. Keep other writers and sensitive files out.

~~~sql
COPY (SELECT 42, 'hello, world'::text) TO '/srv/scratch/demo.csv' WITH (FORMAT csv);
CREATE TABLE imported (id int, label text);
COPY imported FROM '/srv/scratch/demo.csv' WITH (FORMAT csv);
~~~

Only direct, non-hidden names ending in .csv are accepted. The server
creates up to 32 files with exclusive creation and mode 0600. It holds
the directory and file descriptors until shutdown. Reads and subsequent
writes verify the file identity and reject extra links. Each file holds
at most 8 MiB. File writes survive transaction rollback. I/O failures
can leave a partial file. A restart leaves files in place and removes
the server's permission to reopen them through this option.

The regression runner grants this capability inside the run's fresh
results directory. It keeps the pinned source tree read-only. The
differential test in tests/copy_export.py compares exact bytes and
exercises path denial, replacement, restart and transaction failure.
