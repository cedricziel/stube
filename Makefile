.PHONY: check fmt lint test rust-check dart-check

check: rust-check dart-check

rust-check:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --locked -- -D warnings
	cargo test --workspace --locked

dart-check:
	cd clients && dart pub get
	cd clients && dart format --set-exit-if-changed .
	cd clients && dart analyze --fatal-infos
	cd clients/packages/stube_core && dart test

fmt:
	cargo fmt --all
	cd clients && dart format .
