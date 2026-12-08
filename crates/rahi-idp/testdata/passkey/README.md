# Registration bodies for the passkey capture (spec 055 AC-1)

Each `*.json` file is the body a browser sends to rauthy's
`POST /auth/v1/users/{id}/webauthn/register/finish`: `passkey_name` and a
`RegisterPublicKeyCredential` whose `attestationObject` is CBOR in the shape
WebAuthn level 3 section 6.5 fixes.

They are built, not captured from a hardware authenticator, by
`make_fixtures.py` (run it with the directory as its one argument). The key
material is deterministic filler, because the capture never verifies a
signature; it reads the shape and keeps the COSE_Key bytes exactly. The
real-authenticator proof is AC-2: spec 037's software authenticator
registers through a real rauthy and the read's key verifies its assertion.

| File | What the capture must do |
|---|---|
| `es256.json` | record it: `none` attestation, ES256 EC2 key (`-7`) |
| `eddsa_packed.json` | record it: `packed` attestation whose `attStmt` (an `alg`, a `sig` and an `x5c` array) is skipped, EdDSA OKP key (`-8`) |
| `unsupported_alg.json` | record nothing: RS1 (`-65535`) is not one of the four algorithms |
| `malformed.json` | record nothing: the attestation object is cut short |
| `mismatched_raw_id.json` | record nothing: `rawId` is not the attested credential id |

`expected.json` names, for each recorded file, the credential id and the
COSE_Key (both url-safe base64, unpadded) and the algorithm the row must hold.
