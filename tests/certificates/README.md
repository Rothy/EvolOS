# Certificates for tests

These files are worthless on purpose. EvolOS does not trust them. The tests use them to play a [false GitHub](../qemu/fake_github.py) and false providers of models, and only the tests of the [`fetcher`](../../services/fetcher), the [`library`](../../services/library) and [`sharing`](../../services/sharing) trust `root.pem`, to try a connection from start to end. The builds of [`update_test.py`](../qemu/update_test.py) trust it too, to load a new version in QEMU. They say so in their log, and nobody gets them. The private key `server.key` is therefore no secret, and the key of `root.pem` no longer exists.

To make new ones, run this in Git Bash. On Linux, write `/CN` instead of `//CN`:

```sh
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 36500 \
  -keyout root.key -out root.pem -subj "//CN=EvolOS test only, worthless" \
  -addext "keyUsage=critical,keyCertSign"
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -days 36500 \
  -CA root.pem -CAkey root.key \
  -keyout server.key -out server.pem -subj "//CN=EvolOS test only, worthless" \
  -addext "basicConstraints=critical,CA:FALSE" \
  -addext "keyUsage=critical,digitalSignature" \
  -addext "extendedKeyUsage=serverAuth" \
  -addext "subjectAltName=DNS:github.com,DNS:api.github.com,DNS:release-assets.githubusercontent.com,DNS:api.mistral.ai,DNS:evolos.openai.azure.com"
rm root.key
```
