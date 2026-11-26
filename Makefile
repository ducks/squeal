.PHONY: check test lint fetch-upstream install-hooks release

check:
	python3 scripts/check-specs.py

fetch-upstream:
	python3 scripts/fetch-upstream.py

test: check
	python3 -m unittest discover -s tests -p 'test_*.py'

lint: check
	git diff --check

install-hooks:
	git config core.hooksPath .githooks

release:
	@echo 'No release target until an implementation slice defines a releasable artifact.' >&2
	@exit 1
