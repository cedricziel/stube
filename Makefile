.PHONY: check fmt lint test perf-authz rust-check dart-check deny architecture spec-check semver web web-browsers web-check tokens tokens-check tokens-import deploy-check

check: rust-check deny architecture dart-check spec-check semver web-check tokens-check deploy-check

rust-check:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --locked -- -D warnings
	RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --locked
	cargo test --workspace --locked

# Authorization performance gate (authorization design D18): seeds about 1.1 M tuples
# and fails above p99 10 ms cold / 0.5 ms warm at folder depth 20. Not part of `check`.
perf-authz:
	cargo test --release --locked -p stube-authz --test perf -- --ignored --nocapture

architecture:
	python3 -m unittest discover -s scripts/tests
	python3 scripts/check-architecture.py

# Deployment inputs (distribution design D2): image pins and runtime packages.
deploy-check:
	python3 scripts/check-deploy.py

semver:
	scripts/sdk-semver.sh

deny:
	cargo deny --locked check

dart-check:
	cd clients && dart pub get
	cd clients && dart format --set-exit-if-changed .
	cd clients && dart analyze --fatal-infos
	cd clients/packages/stube_core && dart test
	cd clients/packages/stube_tokens && dart test

spec-check:
	openspec validate --all --strict
	python3 -m unittest discover -s scripts/tests
	python3 scripts/check-requires.py

# Web workspace (design D1, D26). Node and pnpm versions come from .nvmrc and package.json.
web:
	pnpm install --frozen-lockfile

# Chromium for the component tests that need a real browser (`web/packages/ui/test/browser`).
web-browsers: web
	pnpm --filter @stube/ui exec playwright install chromium

web-check: web web-browsers
	pnpm run format:check
	pnpm run lint
	@# svelte-check fails on "no input files" until the first component lands.
	@if git ls-files --cached --others --exclude-standard '*.svelte' | grep -q .; then pnpm run svelte-check; \
	else echo "svelte-check: no .svelte files yet"; fi
	pnpm run typecheck
	pnpm run test

# Design tokens (design D19): docs/design/tokens.json is the only place values are edited.
tokens: web
	pnpm --filter @stube/tokens-tools run generate

# Fails on stale generated outputs and on contrast pairs below WCAG minimums.
tokens-check: web
	pnpm --filter @stube/tokens-tools run check

tokens-import: web
	pnpm --filter @stube/tokens-tools run import

fmt: web
	cargo fmt --all
	cd clients && dart format .
	pnpm run format
