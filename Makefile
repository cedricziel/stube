.PHONY: check fmt lint test rust-check dart-check deny architecture spec-check semver

check: rust-check deny architecture dart-check spec-check semver

rust-check:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
	RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --all-features --locked
	cargo test --workspace --all-features --locked

architecture:
	python3 -m unittest discover -s scripts/tests
	python3 scripts/check-architecture.py

semver:
	scripts/sdk-semver.sh

deny:
	cargo deny --locked check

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
