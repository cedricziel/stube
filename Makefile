.PHONY: check fmt rust-check dart-check spec-check

check: rust-check dart-check spec-check

rust-check:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --locked -- -D warnings
	cargo test --workspace --locked

dart-check:
	cd clients && dart pub get
	cd clients && dart format --set-exit-if-changed .
	cd clients && dart analyze --fatal-infos
	cd clients/packages/stube_core && dart test

spec-check:
	openspec validate --all --strict
	python3 -m unittest discover -s scripts/tests
	python3 scripts/check-requires.py

fmt:
	cargo fmt --all
	cd clients && dart format .
