# Datetime literal inputs

The calendar decoder recognizes compact clocks with attached offsets, dotted date fields, fractional Julian days, the allballs UTC midnight keyword, and the DST modifier on a fixed abbreviation. Conflicting special timestamps are rejected before numeric zone parsing. The time and timetz decoder accepts the ISO time designator and resolves dated zone names using calendar or Julian dates.

Run from the repository root inside the Nix shell.

```sh
cargo build --bin squeal
python3 tests/horology_input.py
python3 tests/time_input.py
python3 tests/timetz.py
python3 tests/timestamp_input.py
python3 tests/date_input_order.py
make lint
```

The focused test compares returned frames on success and SQLSTATE, primary message, detail, position and hint on error. The five tests compare 53 new cases, 66 time cases, 98 timetz cases plus nine wire conversations, 86 timestamp cases and 161 date input cases against PostgreSQL 18.7.

The additional local check ran `bash run-hor.sh target/debug/squeal`, a temporary launcher for the pinned pg_regress with `--use-existing date time timetz timestamp timestamptz interval horology`. The first six files matched. The literal section of horology still needs German and Postgres DMY display support in the DateStyle slice. Arithmetic, comparison and formatting sections are outside this slice. The limited timetz zone inventory still applies.
