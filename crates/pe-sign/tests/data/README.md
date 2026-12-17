Test identities for pe-sign. They exist only for these tests; the keys
inside are public. Password for every file: `pagefern-test`.

- `rsa.p12`: self-signed RSA 2048 ("Test Signer RSA"), AES (OpenSSL 3 default).
- `ec256.p12`: self-signed ECDSA P-256 ("Test Signer P-256").
- `chain384-3des.p12`: ECDSA P-384 ("Zoë Example") issued by "Pagefern Test CA"
  (RSA, `ca.crt`), with the older 3DES encryption.
- `ec256.pem`: the same key and certificate as `ec256.p12`, as unencrypted PEM
  (`openssl pkcs12 -in ec256.p12 -nodes`), for `Identity::from_pem`.
