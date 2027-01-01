"""Compare CSV exports and ensure that file access remains opt-in and bounded."""
from contextlib import closing
import os
from pathlib import Path
import tempfile

from copy_directory import check
from search_path_reference import NamedClient
from storage import Server
from transaction_timeout_reference import reference


def observe(port, directory):
    observations = []
    path = directory / 'roundtrip.csv'
    with closing(NamedClient(port)) as client:
        for select in [
            "SELECT 1, '東京'::text, NULL::text, ''::text",
            """SELECT 'left,right'::text, 'quote"here'::text, E'line\\nnext'::text""",
            "SELECT E'\\u3042'",
            "SELECT 1 WHERE false",
            "SELECT true, 123::bigint",
        ]:
            for options in ['(FORMAT csv)', "(FORMAT csv, ENCODING 'UTF8')"]:
                response = check(client, f"COPY ({select}) TO '{path}' WITH {options}")
                observations.append((response, path.read_bytes()))
        check(client, 'CREATE TABLE csv_input(b bool, i bigint)')
        observations.append(check(client, f"COPY csv_input FROM '{path}' WITH (FORMAT csv)"))
        observations.append(check(client, 'SELECT * FROM csv_input'))
        check(client, 'BEGIN')
        observations.append(check(client, f"COPY (SELECT i FROM csv_input) TO '{path}' WITH (FORMAT csv)"))
        check(client, 'ROLLBACK')
        observations.append(path.read_bytes())
        check(client, 'CREATE TEMP TABLE lines (id int, "mess,age" text, label text)')
        check(client, r"""INSERT INTO lines VALUES
              (3, E'Mac\rstyle', NULL),
              (1, E'DOS\r\nstyle', ''),
              (2, E'Unix\nstyle', E'esc\\ape'),
              (4, E'a\\r\\\r\\\n\\nb', 'it''s "quoted"'),
              (5, E'back\\slash', 'a,b'),
              (6, '\.', '東京')""")
        for source, options in [
            ('lines', 'csv'),
            ('lines', r"csv quote '''' escape E'\\'"),
            ('lines', r"csv quote as '''' escape as E'\\'"),
            ('lines', "(format csv, header, quote '''')"),
            ('lines', "(escape '!', quote '''', format csv, force_quote *)"),
            ('lines (label, id)', '(format csv, header)'),
            ('lines ("mess,age")', 'csv'),
            ('lines', '(format text, header)'),
            ('(SELECT * FROM lines ORDER BY id)', ''),
            ('(SELECT * FROM lines ORDER BY id)', '(format text)'),
            ('(SELECT * FROM lines WHERE false)', '(format csv, header)'),
            ('csv_input', 'csv'),
        ]:
            response = check(client, f"COPY {source} TO '{path}' {options}")
            observations.append((response, path.read_bytes()))
        for options, code in [
            ("(format csv, quote ',')", '22023'),
            ("(format csv, quote '')", '0A000'),
            ("(format csv, escape 'あ')", '0A000'),
            ("(format csv, quote '?', quote '!')", '42601'),
            ("(format text, quote '!')", '0A000'),
            ("(format text, escape '!')", '0A000'),
        ]:
            observations.append(check(client, f"COPY lines TO '{path}' {options}", code))
    return observations


def boundaries(port, directory):
    outside = directory.parent / 'outside.csv'
    outside.write_text('private')
    (directory / 'link.csv').symlink_to(outside)
    (directory / 'existing.csv').write_text('existing')
    (directory / 'sub').mkdir()
    os.mkfifo(directory / 'pipe.csv')
    with closing(NamedClient(port)) as client:
        def export(path, code='42501'):
            check(client, f"COPY (SELECT 42) TO '{path}' WITH (FORMAT csv)", code)

        for name in ['../outside.csv', 'sub/file.csv', 'existing.csv', 'link.csv', 'pipe.csv',
                     'pg_regress.log', '.hidden.csv', './data.csv', '/test.csv']:
            export(f'{directory}/{name}')
        export('file.csv')
        check(client, f"COPY csv_input TO '{directory}/link.csv' csv", '42501')
        check(client, f"COPY (SELECT 1) TO '{directory}/../outside.csv'", '42501')
        assert outside.read_text() == 'private'
        assert (directory / 'existing.csv').read_text() == 'existing'
        check(client, f"COPY csv_input FROM '{directory}/existing.csv' WITH (FORMAT csv)", '42501')
        path = directory / 'new.csv'
        export(path, None)
        assert path.stat().st_mode & 0o077 == 0
        path.rename(directory / 'moved.csv')
        path.symlink_to(outside)
        check(client, 'BEGIN')
        export(path)
        check(client, 'SELECT 1', '25P02')
        check(client, 'ROLLBACK')
        assert outside.read_text() == 'private'
        assert (directory / 'moved.csv').read_bytes() == b'42\n'


def main():
    with tempfile.TemporaryDirectory(prefix='squeal-export-') as temp:
        base = Path(temp)
        pg_files, scratch = base / 'reference_files', base / 'scratch'
        pg_files.mkdir()
        scratch.mkdir()
        pg = reference(base)
        try:
            expected = observe(pg.port, pg_files)
        finally:
            pg.kill()
        options = ['--copy-scratch-dir', scratch]
        db = Server(base / 'store', base, extra=options)
        try:
            actual = observe(db.port, scratch)
            for left, right in zip(expected, actual, strict=True):
                assert left == right, (left, right)
            boundaries(db.port, scratch)
        finally:
            db.kill()
        for extra in [options, []]:
            db = Server(base / 'store', base, extra=extra)
            try:
                with closing(NamedClient(db.port)) as client:
                    target = scratch / ('roundtrip.csv' if extra else 'disabled.csv')
                    check(client, f"COPY csv_input TO '{target}' csv", '42501')
                    check(client, f"COPY (SELECT 2) TO '{target}'", '42501')
                    check(client, f"COPY (SELECT 2) TO '{target}' WITH (FORMAT csv)", '42501')
                    check(client, f"COPY csv_input FROM '{scratch}/roundtrip.csv' WITH (FORMAT csv)", '42501')
            finally:
                db.kill()
        print(len(expected), 'COPY export checks matched PostgreSQL, scratch boundaries passed')


if __name__ == '__main__':
    main()
