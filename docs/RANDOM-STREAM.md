# Session random draws

Slice 564 supplies a native stream for PostgreSQL 18.7 random functions.
Each stream obtains entropy on first use or starts directly from an explicit
seed. SplitMix64 expands the signed seed into `xoroshiro128**` state. Uniform
draws take 52 high bits, and each standard normal uses two draws in a
Box-Muller transform. Inclusive integer ranges use rejection sampling on
the unsigned width so the entire signed 64-bit interval fits.

Numeric draws preserve the greater input scale and work in exact decimal
units. The width can have one more digit than a stored result. The generator
draws the most significant four base-10000 groups first, then consumes
batches in PostgreSQL's order and rejects values above the true width.
This preserves the stream position across mixed calls. Equal bounds return
their common value without consuming a draw.

## Verification

Run these commands in the Nix shell.

```sh
cargo test --bin squeal random_stream
cargo test --bin squeal sql::numeric
make lint
```

Lint, all three stream tests and seven existing numeric tests passed.
The mixed-sequence test uses observations from the pinned PostgreSQL
reference. The following script reproduces the observations from the
repository root.

```sh
PYTHONPATH=tests python3 - <<'PY'
from pathlib import Path
from tempfile import TemporaryDirectory
from transaction_timeout_reference import reference
from routine_languages import run

draws = [
    'random()', 'random_normal()',
    'random((-9223372036854775808)::bigint,9223372036854775807)',
    'random(17,92)', 'random(9.0,9.000)', 'random(-1.12,5.1)',
    'random(1e-19,6e-19)', 'random(-0.01,1.1234567890123456789012)',
    'random(-1e34,1e34)', 'random(-1e40,3.000)', 'random()'
]
with TemporaryDirectory() as tmp:
    pg = reference(Path(tmp))
    try:
        for seed in (-1, -0.376, 0.59, 1, 0):
            sql = f'SELECT setseed({seed})' + ''.join(f'; SELECT {d}' for d in draws)
            print(seed, run(pg.port, sql))
    finally:
        pg.kill()
PY
```

The normal comparison allows an absolute error below 1e-14 for differences
between math libraries. Other observations use exact values including
numeric display scale. Additional checks cover invalid bounds, seed
endpoints and a range whose width exceeds the numeric storage limit.

## Scope

This stream is for SQL sampling. Security-sensitive random bytes must use
the operating system directly. Session wiring, SQL signatures, binding,
named arguments and qualification of the complete upstream random file
are outside this slice. No upstream file is counted here.
