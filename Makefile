.PHONY: check fmt lint test rust-check machete swift-check tv-check dart-check dart-check-packages dart-check-general dart-check-photos check-dart-visuals deny architecture spec-check semver web web-browsers web-check tokens tokens-check tokens-import deploy-check postgres-compatibility-check openapi api-client api-check example-module

check: rust-check deny architecture dart-check check-dart-visuals spec-check semver web-check tokens-check deploy-check api-check

# CI runs `rust-check` as parallel jobs, the `rust-*` targets below. The latency
# harness is `test = false` in `stube`, so only the targets that name it run it. A new
# crate falls into `rust-test-rest` without any change here.
RUST_MEDIA := stube-photos stube-files stube-identity
RUST_TEST := cargo test --locked --no-fail-fast

rust-check: rust-lint rust-test-latency rust-test-server rust-test-media rust-test-rest

rust-lint:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets --locked -- -D warnings
	cargo clippy -p stube --test search_latency --locked -- -D warnings
	RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace --locked

rust-test-latency:
	$(RUST_TEST) -p stube --test search_latency

# CI runs this suite in parts, like `dart-check-photos`. Each part takes its share of the test
# files; the first one also runs the unit and doc tests.
rust-test-server:
	tests=$$(cargo metadata --no-deps --locked --format-version 1 \
	  | jq -r '.packages[] | select(.name == "stube").targets[] | select(.kind == ["test"] and .test).name' \
	  | LC_ALL=C sort | awk 'NR % $(PARTS) == $(PART) % $(PARTS) { print "--test " $$1 }') \
	  && test -n "$$tests" && $(RUST_TEST) -p stube $(if $(filter 1,$(PART)),--lib --bins) $$tests
	$(if $(filter 1,$(PART)),$(RUST_TEST) -p stube --doc)

# The module in examples/modules, built as its author would and run on this server. Needs
# `wasm-tools` and the Rust target `wasm32-unknown-unknown`.
example-module:
	examples/modules/inventory/build.sh
	$(RUST_TEST) -p stube --test example_module -- --ignored

rust-test-media:
	$(RUST_TEST) $(addprefix -p ,$(RUST_MEDIA))

rust-test-rest:
	$(RUST_TEST) --workspace $(addprefix --exclude ,stube $(RUST_MEDIA))

# Unused dependencies (CI runs this in its own job; needs `cargo install cargo-machete`).
machete:
	cargo machete

architecture:
	python3 -m unittest discover -s scripts/tests
	python3 -m unittest discover -s tools/ml-export -p 'test_*.py'
	python3 scripts/check-architecture.py
	python3 scripts/check-client-boundaries.py

# Deployment inputs (distribution design D2): image pins and runtime packages.
deploy-check:
	python3 scripts/check-deploy.py

postgres-compatibility-check:
	cargo build --locked -p stube
	scripts/postgres-compatibility/restore.sh

semver:
	scripts/sdk-semver.sh

deny:
	cargo deny --locked check

# The client workspace holds Flutter members, so it resolves with `flutter pub get` and is
# analysed by `flutter analyze`; pure-Dart packages keep `dart test`.
dart-check: dart-check-packages dart-check-general dart-check-photos

dart-check-packages:
	cd clients && flutter pub get
	cd clients && dart format --set-exit-if-changed .
	cd clients && flutter analyze --fatal-infos
	cd clients/packages/stube_core && dart test
	cd clients/apps/desktop && flutter test
	cd clients/packages/stube_tokens && dart test
	cd clients/packages/stube_api && dart test
	cd clients/tools/stube_api_gen && dart test
	cd clients/packages/stube_ui && flutter test
	cd clients/packages/stube_module && flutter test
	cd clients/packages/stube_photos && flutter test

dart-check-general:
	cd clients/apps/general && flutter test

# CI runs the photos suite in parts: PART=1 PARTS=4 runs every fourth test file, starting with the
# first. The default is all of them.
PART ?= 1
PARTS ?= 1
dart-check-photos:
	cd clients/apps/photos && files=$$(find test -name '*_test.dart' | LC_ALL=C sort \
	  | awk 'NR % $(PARTS) == $(PART) % $(PARTS)') && test -n "$$files" && flutter test $$files

# Colours, text sizes and insets come from the tokens (mobile-apps design D6).
check-dart-visuals:
	python3 scripts/check-dart-visuals.py

# `architecture` owns the full scripts/tests suite.
spec-check:
	openspec validate --all --strict
	python3 -m unittest discover -s scripts/tests -p test_check_requires.py
	python3 scripts/check-requires.py

# Web workspace (design D1, D26). Node and pnpm versions come from .nvmrc and package.json.
# Installs the workspace and builds the shell, which `stube-web` embeds (MVP reconciliation F24),
# and every module's web UI, which its crate embeds.
web:
	pnpm install --frozen-lockfile
	pnpm --filter @stube/shell build
	pnpm --filter "./server/crates/*/web" build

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

# The committed OpenAPI document (`server/openapi.json`), for the Dart and TypeScript generators.
openapi:
	cargo run -q -p stube --locked -- openapi > server/openapi.json
	cargo test -q -p stube-openapi-fixtures --locked -- --ignored write_fixture

# Regenerates the document, the shape fixture, `stube_api`'s generated sources and the web client's types.
api-client: openapi
	cd clients && dart pub get
	cd clients && dart run stube_api_gen ../server/openapi.json packages/stube_api/lib/src/generated swift/StubeAPI/Sources/StubeAPI/Generated
	cd clients && dart format packages/stube_api/lib/src/generated
	pnpm install --frozen-lockfile
	pnpm --filter @stube/sdk run generate-openapi "$(CURDIR)/server/openapi.json" -o "$(CURDIR)/web/packages/sdk/src/generated/openapi.d.ts"

# Fails when the committed document, fixture or generated sources are stale.
api-check:
	@set -eu; pnpm install --frozen-lockfile >/dev/null; tmp=$$(mktemp -d); trap 'rm -rf "$$tmp"' EXIT; \
	cargo run -q -p stube --locked -- openapi > "$$tmp/openapi.json"; \
	diff -u server/openapi.json "$$tmp/openapi.json"; \
	STUBE_OPENAPI_FIXTURE="$$tmp/utoipa.json" cargo test -q -p stube-openapi-fixtures --locked -- --ignored write_fixture >/dev/null; \
	diff -u clients/tools/stube_api_gen/test/fixtures/utoipa.json "$$tmp/utoipa.json"; \
	pnpm --filter @stube/sdk run generate-openapi "$$tmp/openapi.json" -o "$$tmp/openapi.d.ts" >/dev/null; \
	diff -u web/packages/sdk/src/generated/openapi.d.ts "$$tmp/openapi.d.ts"; \
	cd clients; \
	dart pub get >/dev/null; \
	dart run stube_api_gen "$$tmp/openapi.json" "$$tmp/generated" "$$tmp/swift"; \
	dart format "$$tmp/generated" >/dev/null; \
	diff -ru packages/stube_api/lib/src/generated "$$tmp/generated"; \
	diff -ru swift/StubeAPI/Sources/StubeAPI/Generated "$$tmp/swift"

# The Swift packages, on macOS or Linux. Not part of `check`, because it needs Swift 6.
swift-check:
	cd clients/swift/StubeAPI && swift test
	cd clients/swift/StubeFiles && swift test

# Stube TV's signed simulator build, on macOS with Xcode 27 and XcodeGen. Builds a
# disposable copy outside the repository and never launches a simulator or runs tests.
tv-check:
	@set -eu; \
	if [ "$$(uname -s)" != Darwin ]; then echo "tv-check needs macOS" >&2; exit 1; fi; \
	if ! xcodebuild -version | grep -Eq '^Xcode 27([.]|$$)'; then echo "tv-check needs Xcode 27" >&2; exit 1; fi; \
	if ! command -v xcodegen >/dev/null 2>&1; then echo "tv-check needs XcodeGen" >&2; exit 1; fi; \
	work=$$(mktemp -d); \
	trap 'rm -rf "$$work"' EXIT HUP INT TERM; \
	mkdir -p "$$work/clients/apps/tv" "$$work/clients/swift/StubeAPI"; \
	cp -R clients/apps/tv/project.yml clients/apps/tv/Sources clients/apps/tv/TopShelf "$$work/clients/apps/tv/"; \
	cp -R clients/swift/StubeAPI/Package.swift clients/swift/StubeAPI/Sources clients/swift/StubeAPI/Tests "$$work/clients/swift/StubeAPI/"; \
	(cd "$$work/clients/apps/tv" && xcodegen generate); \
	if [ "$$(plutil -extract UIRequiredDeviceCapabilities.0 raw "$$work/clients/apps/tv/TopShelf.plist" 2>/dev/null)" != arm64 ]; then \
		echo "tv-check: App Store Connect refuses a Top Shelf extension that does not require arm64" >&2; exit 1; \
	fi; \
	arch=$$(uname -m); \
	xcodebuild -project "$$work/clients/apps/tv/StubeTV.xcodeproj" -scheme StubeTV -configuration Debug \
		-destination "generic/platform=tvOS Simulator" \
		ARCHS="$$arch" ONLY_ACTIVE_ARCH=YES -jobs 2 \
		CODE_SIGNING_ALLOWED=YES CODE_SIGN_STYLE=Automatic DEVELOPMENT_TEAM=WPW3QSLZ2F \
		-derivedDataPath "$$work/build" build; \
	binary="$$work/build/Build/Products/Debug-appletvsimulator/StubeTV.app/StubeTV"; \
	test -x "$$binary" || { echo "tv-check: missing built binary $$binary" >&2; exit 1; }; \
	actual=$$(xcrun dyld_info -section __TEXT __entitlements "$$binary" \
		| sed -n 's/^0x[[:xdigit:]]*: //p' | xxd -r -p \
		| plutil -extract application-identifier raw - 2>/dev/null || true); \
	expected=WPW3QSLZ2F.dev.getstube.tv; \
	if [ "$$actual" != "$$expected" ]; then \
		echo "tv-check: expected application-identifier $$expected, got '$$actual'" >&2; exit 1; \
	fi; \
	echo "tv-check: signed simulator binary carries $$actual"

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
