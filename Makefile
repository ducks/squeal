.PHONY: check test lint fetch-upstream build-reference test-reference test-wire test-sql test-upstream test-transactions test-storage bench-storage install-hooks release

check:
	python3 scripts/check-specs.py

fetch-upstream:
	python3 scripts/fetch-upstream.py

build-reference: fetch-upstream
	python3 scripts/build-reference.py

test-reference:
	cargo build
	python3 tests/reference_runner.py

test-wire:
	cargo build --bin squeal
	python3 tests/wire_server.py

test-sql:
	cargo build --bin squeal
	python3 tests/sql_differential.py

test-transactions:
	cargo build --bin squeal
	python3 tests/transactions.py

test-storage:
	cargo build --bin squeal
	cargo build --bin squeal --features fault-injection --target-dir target/faults
	python3 tests/storage.py

bench-storage:
	cargo build --release --bin squeal
	python3 scripts/bench-storage.py

test-upstream:
	cargo build
	cargo run -- run --engine squeal --server target/debug/squeal --profile boolean

test: check
	cargo test
	python3 -m unittest discover -s tests -p 'test_*.py'

lint: check
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings
	git diff --check

install-hooks:
	git config core.hooksPath .githooks

release:
	@echo 'No release target until an implementation slice defines a releasable artifact.' >&2
	@exit 1
