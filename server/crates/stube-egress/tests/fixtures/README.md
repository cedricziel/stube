# Egress test TLS fixtures

These certificates are synthetic test-only fixtures for the local HTTPS server. They are not
trusted anywhere else and must never be used outside tests.

`ca.pem` signs `cert.pem`; the leaf covers the test host names (`good.example`,
`first.example`, `second.example`, `direct.example`, and the other names in `subjectAltName`).
`key.pem` is the matching leaf private key.

Regenerate them from the repository root with OpenSSL:

```sh
cd server/crates/stube-egress/tests/fixtures
printf '%s\n' \
  'basicConstraints=critical,CA:FALSE' \
  'keyUsage=critical,digitalSignature,keyEncipherment' \
  'extendedKeyUsage=serverAuth' \
  'subjectAltName=DNS:good.example,DNS:first.example,DNS:second.example,DNS:other.example,DNS:files.example.net,DNS:school.example,DNS:redirect.example,DNS:inward.example,DNS:public.example,DNS:rebound.example,DNS:rebind.example,DNS:slow.example,DNS:big.example,DNS:answer.example,DNS:plain.example,DNS:direct.example,DNS:*.example.org' \
  > leaf.ext
openssl req -x509 -newkey rsa:2048 -nodes -keyout ca.key -out ca.pem -days 3650 \
  -subj "/CN=Stube Egress Test CA" \
  -addext "basicConstraints=critical,CA:TRUE" \
  -addext "keyUsage=critical,keyCertSign,cRLSign"
openssl req -newkey rsa:2048 -nodes -keyout key.pem -out leaf.csr -subj "/CN=good.example"
openssl x509 -req -in leaf.csr -CA ca.pem -CAkey ca.key -CAcreateserial -out cert.pem \
  -days 3650 -extfile leaf.ext
rm leaf.ext leaf.csr ca.key ca.srl
```
