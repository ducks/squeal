"""Compare session zone offsets, local calendar masks and fractional rounding."""
import re

from storage import ROOT
from zoned_parts import compare, fixture


def statements():
    source = ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamptz.sql'
    script = source.read_text()
    yield from fixture(script)
    block = script.split('-- TO_CHAR()')[1].split('CREATE TABLE TIMESTAMPTZ_TST')[0]
    selected = re.findall(r'^(?:SELECT|SET|RESET) [^;]+;', block, re.MULTILINE)
    assert len(selected) == 50, selected
    yield from selected
    yield 'CREATE TABLE instants (stamp timestamptz)'
    timestamps = ('4714-11-24 00:00:00+00 BC', 'epoch', '2024-03-10 09:59:59.999999+00',
                  '2024-03-10 10:00:00+00', '2024-11-03 08:30+00', '2024-11-03 09:30+00',
                  '294276-12-31 23:59:59.999999+00', 'infinity', '-infinity')
    yield 'INSERT INTO instants VALUES (NULL), ' + ', '.join(f"('{s}')" for s in timestamps)
    mask = 'YYYY-MM-DD BC DAY D HH24:MI:SS.US OF FMOF TZH:TZM FMTZH:FMTZM TZ tz'
    for zone in ['UTC', 'America/Los_Angeles', 'Asia/Kathmandu', 'Europe/London',
                 '00:00', '-00:00', '+00:00', '00:30', '-00:30', '+02:15', '-13:45']:
        yield f"SET timezone TO '{zone}'"
        yield 'SHOW timezone'
        yield "SELECT current_setting('TimeZone')"
        yield f"SELECT to_char(stamp, '{mask}') FROM instants"
        yield "SELECT timestamptz '2000-01-01 00:00', timestamptz 'epoch'"
    yield "SET timezone TO 'UTC'"
    for digits in ['0000005', '0000015', '12345678', '9999999']:
        yield f"SELECT timestamptz '1999-12-31 23:59:59.{digits}Z'"


if __name__ == '__main__':
    compare(statements(), 'zoned formatting')
