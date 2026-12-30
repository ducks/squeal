"""Compare timestamp constructors, displacement syntax and historical zone rules."""
import re

from storage import ROOT
from zoned_parts import compare


def statements():
    script = (ROOT / '.cache/reference/postgresql-18.7/src/test/regress/sql/timestamptz.sql').read_text()
    section = script.split('-- test timestamptz constructors')[1].split('-- generate_series')[0]
    selected = re.findall(r'^(?:set |SELECT |WITH |RESET )[^;]*;', section, re.M)
    others = re.findall(r'^SELECT make_timestamptz\([^;]*;', script.split('-- generate_series for timestamptz')[1], re.M | re.I)
    assert len(selected) == 20 and len(others) == 3, (selected, others)
    yield "SET DateStyle TO 'Postgres, MDY'"
    yield from selected
    yield "SET TimeZone TO 'UTC'"
    yield from others[:2]
    yield "SET TimeZone TO 'America/Los_Angeles'"
    yield others[-1]
    yield "SET DateStyle TO 'ISO, MDY'"
    for session in ['UTC', 'America/New_York', 'Asia/Kathmandu']:
        yield f"SET timezone TO '{session}'"
        for fields in ['2024,3,10,2,30,0', '2024,11,3,1,30,0', '2024,7,1,10,15,5.1234567',
                       '1999,12,31,23,59,60', '-1,12,31,23,59,59.999999']:
            yield f"SELECT make_timestamptz({fields})"
            for zone in ['America/New_York', 'EST', 'EDT', 'ABC8DEF', 'PST8PDT,M3.2.0,M11.1.0']:
                yield f"SELECT make_timestamptz({fields},'{zone}')"
    yield "SET timezone TO 'UTC'"
    for zone in ['+0', '+', '-', '+1', '-00:45', '+0001', '-930', '+15:59:59', '+01::30',
                 '+1:3:4', '-1:00:60', '+01:60', '+1560', '+1610', '+2147483648', '10:30',
                 '+invalid', '', 'UTC', 'GMT+2', 'Asia/Kathmandu', 'Unknown/Zone', 'msk', 'ä' * 130, 'z' * 300]:
        yield f"SELECT make_timestamptz(2020,2,29,23,59,59.999999,'{zone}')"
    for fields in ['2024,2,30,0,0,0', '2024,1,1,24,1,0', '0,1,1,1,1,1',
                   '294276,12,31,23,59,59.999999', '-4714,11,24,0,0,0',
                   '205000,7,10,17,32,1', 'NULL,2,29,0,0,0']:
        for zone in ["'+01'", "'-01'", "'Europe/Helsinki'", 'NULL']:
            yield f"SELECT make_timestamptz({fields},{zone})"


if __name__ == '__main__':
    compare(statements(), 'timestamp construction')
