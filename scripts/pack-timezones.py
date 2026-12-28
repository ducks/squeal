"""Pack deduplicated PostgreSQL 18.7 TZif files and abbreviation rules."""
from pathlib import Path
from struct import unpack_from

root = Path(__file__).resolve().parents[1]
share = root / '.cache/core-reference/install/share/postgresql'
output = root / 'data/timezone'
source = share / 'timezone'
data = bytearray()
ranges = {}
with (output / 'zones.index').open('w') as index:
    for path in sorted(source.rglob('*')):
        if not path.is_file():
            continue
        zone = path.read_bytes()
        assert zone.startswith(b'TZif')
        if zone not in ranges:
            start = len(data)
            data.extend(zone)
            ranges[zone] = (start, len(data))
        # TZif v2+ carries a 32-bit compatibility block, then a 64-bit block.
        utc, std, leap, count, types, chars = unpack_from('>6I', zone, 20)
        pos = 44 + count * 5 + types * 6 + chars + leap * 8 + std + utc
        assert zone[pos:pos+4] == b'TZif'
        count = unpack_from('>I', zone, pos+32)[0]
        last = unpack_from('>q', zone, pos+44+8*(count-1))[0] if count else -2**63
        print(path.relative_to(source), *ranges[zone], last, file=index)
(output / 'zones.tzif').write_bytes(data)
with (output / 'abbreviations.txt').open('w') as rules:
    for group in ['Default', 'Australia', 'India']:
        for line in (share / 'timezonesets' / group).read_text().splitlines():
            fields = line.partition('#')[0].split()
            if fields and not fields[0].startswith('@'):
                print(group, *fields, file=rules)
