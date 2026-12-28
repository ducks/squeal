"""Build TIME and TIMETZ data from the pinned reference installation."""
from pathlib import Path
import struct

ROOT = Path(__file__).resolve().parents[1]
SHARE = ROOT / '.cache/reference/install/share/postgresql'


def fixed_offset(data):
    # Skip the compatibility block. The 64-bit block includes older offsets.
    assert data[:4] == b'TZif' and data[4] in b'234'
    utc, std, leap, transitions, types, names = struct.unpack_from('>6I', data, 20)
    start = 44 + transitions * 5 + types * 6 + names + leap * 8 + std + utc
    assert data[start:start + 4] == b'TZif'
    transitions, types = struct.unpack_from('>2I', data, start + 32)
    first = start + 44 + transitions * 9
    offsets = {struct.unpack_from('>i', data, first + i * 6)[0] for i in range(types)}
    return next(iter(offsets)) if len(offsets) == 1 else None


def main():
    zones = SHARE / 'timezone'
    entries = {str(file.relative_to(zones)).lower(): fixed_offset(file.read_bytes())
               for file in zones.rglob('*') if file.is_file()}
    assert entries
    (ROOT / 'data/timezone/New_York').write_bytes((zones / 'America/New_York').read_bytes())
    for line in (SHARE / 'timezonesets/Default').read_text().splitlines():
        words = line.partition('#')[0].split()
        if words:
            assert not words[0].startswith('@')
            entries[words[0].lower()] = words[1]
    fixed = [f'{key} {value}\n' for key, value in sorted(entries.items())
             if value is not None and str(value).lstrip('+-').isdigit()]
    (ROOT / 'data/timezone/time-offsets.txt').write_text(''.join(fixed))
    for dated, name in enumerate(['time-zones.txt', 'dated-time-zones.txt']):
        values = sorted(key for key, value in entries.items() if (value is None) == dated)
        (ROOT / 'data/timezone' / name).write_text(''.join(v + '\n' for v in values))


if __name__ == '__main__':
    main()
