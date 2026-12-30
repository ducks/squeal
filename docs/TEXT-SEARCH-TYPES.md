# Text search expressions (560)

Squeal parses tsquery into a bounded postfix tree. It supports grouping,
negation, conjunction, disjunction, phrase distance, prefix and weight
modifiers. The binary protocol preserves the ordered tree. Durable text
preserves right-nested groups even where SQL display omits parentheses.

Phrase execution aligns possible end positions by operand width. Negated
operands carry excluded positions. An absent alternative contributes no
width. Stripped vectors support word matches without providing positions.

The executor supports query composition, node counting, vector editing,
lexeme array conversion and unnest in both FROM and the select list.
Cover density uses the existing latest-hit calculation for conjunctions
and a bounded sliding window for phrases and alternatives. Frequency
ranking uses weighted term occurrences or two-term proximity.

## Checks

The unchanged pinned PostgreSQL 18.7 tstypes file passed in isolation on
an in-memory Squeal server. It uses session-local extra_float_digits and
expressions on literal values. It needs no prior database fixtures.
This result is separate from the full schedule count.

Run inside nix-shell from the repository root with the pinned builds present.

```sh
cargo build --bin squeal
python3 tests/query_type.py
python3 tests/query_match.py
python3 tests/query_rank.py
python3 tests/search_vector.py
python3 tests/tsvector_storage.py
make lint
(
set -eu
base=$(realpath .cache/core-reference)
src=$base/postgresql-18.7/src/test/regress
out=$(mktemp -d "$PWD/evidence/runs/pair-XXXXXX")
mkdir -p "$out/results"
port=$(python3 -c 'import socket;s=socket.socket();s.bind(("127.0.0.1",0));print(s.getsockname()[1])')
target/debug/squeal --listen 127.0.0.1:$port --database regression \
  --regress-module "$base/build/src/test/regress/regress.so" \
  --copy-from-dir "$src/data" --copy-scratch-dir "$out/results" >"$out/server.log" 2>&1 &
pid=$!
trap 'kill "$pid" || true' EXIT
sleep 0.5
cd "$out"
export LC_ALL=C TZ=UTC
"$base/build/src/test/regress/pg_regress" --bindir="$base/install/bin" \
  --inputdir="$src" --outputdir="$out" --expecteddir="$src" \
  --dlpath="$base/build/src/test/regress" --host=127.0.0.1 --port=$port \
  --user=squeal_regress --dbname=regression --encoding=UTF8 --use-existing tstypes
)
```

The PostgreSQL comparisons matched 196 query observations and 96 vector
observations per WAL layout, 111 matching observations and 217 ranking
observations. Both storage tests passed.

## Limits

Queries allow 256 operands, 511 nodes and 64 KiB of canonical text.
Configuration-driven to_tsquery normalization still accepts only flat
phrase or conjunction chains. Advanced dictionary behavior, complete
catalog coverage for search overloads and notices for empty input remain
open. Frequency ranking excludes normalized scores, negation, phrases
and larger conjunctions. Structured cover density excludes negation and
caps the product of squared hit count and operand count at one million.
Full planner and index parity remain separate work.
