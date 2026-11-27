.PHONY: check test lint fetch-upstream build-reference test-reference test-wire install-hooks release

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
