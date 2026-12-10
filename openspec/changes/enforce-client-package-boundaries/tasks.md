# Tasks

## 1. Boundary checker

- [x] 1.1 Add failing unit cases for allowed and forbidden Dart dependency/import edges, then implement the Dart package boundary checker and verify its focused tests pass.
- [x] 1.2 Add failing unit cases for allowed and forbidden web dependency/import edges, then implement the web package boundary checker and verify its focused tests pass.
- [x] 1.3 Run the checker against the current workspace, resolve any real violations without broad exceptions, and verify both checker suites pass.

## 2. Integrate and document

- [x] 2.1 Add the boundary checks to `make check` and update relevant client and web contribution guidance; verify `make architecture` and the documentation links/checks pass.
- [x] 2.2 Run `make check` and the project `verify` skill; record any environment limitation and confirm the boundary checker runs in the standard verification path. (`make check` and `verify` both reached Rust linking but failed in `stube-ml` with ONNX Runtime linker errors unrelated to these changes.)
