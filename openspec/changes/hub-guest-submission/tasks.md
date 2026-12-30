## 1. Anonymous Files transport

- [x] 1.1 Prove isolation in guest_request_test.dart before implementing redemption and same-origin upload with stable retries for the signed-out screen.
- [ ] 1.2 Run focused tests, analysis, spec-check and verify before PR and check required CI.

## 2. Submit from Apple Hub

- [x] 2.1 Prove review, cancellation, receipt and refusal in guest_page_test.dart before adding the signed-out action, picker and instructions.
- [ ] 2.2 Run widget tests, visual review, Dart checks, spec-check and verify before PR and check required CI.

## 3. Refuse files that change while reading

- [x] 3.1 Start with `a guest file that ends short is refused as a read error`, `a guest file that grows is refused as a read error` and `a picker read error offers choosing again without uploading`. Reject short reads and growth with a pathless `FileSystemException` before sending, keep oversized files refused, and offer choosing again.
