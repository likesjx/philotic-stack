#!/usr/bin/env python3
"""Stand-in for the iPhone signer in tests.

It builds the approval block exactly the way PhiloticKit's BuildApproval does:
an OpenSSH SSHSIG envelope around a raw P-256 ECDSA signature (r||s), which is
what the Secure Enclave returns. Needs the `cryptography` package.

  sshsig_p256.py keygen KEY SIGNERS     new P-256 key + allowed-signers line
  sshsig_p256.py bundle KEY PAYLOAD     print the PHILOTIC BUILD APPROVAL block
  sshsig_p256.py vector                 print a fixed vector for the Swift test
"""
import base64, hashlib, struct, sys

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.asymmetric.utils import decode_dss_signature

NAMESPACE = b"philotic-build"
PRINCIPAL = "beacon-build-approver"


def string(b: bytes) -> bytes:
    return struct.pack(">I", len(b)) + b


def mpint(b: bytes) -> bytes:
    b = b.lstrip(b"\x00")
    if b and b[0] & 0x80:
        b = b"\x00" + b
    return string(b)


def public_blob(x963: bytes) -> bytes:
    return string(b"ecdsa-sha2-nistp256") + string(b"nistp256") + string(x963)


def signed_data(message: bytes, namespace: bytes = NAMESPACE) -> bytes:
    return (b"SSHSIG" + string(namespace) + string(b"") + string(b"sha512")
            + string(hashlib.sha512(message).digest()))


def armor(x963: bytes, raw_sig: bytes, namespace: bytes = NAMESPACE) -> str:
    sig = string(b"ecdsa-sha2-nistp256") + string(mpint(raw_sig[:32]) + mpint(raw_sig[32:]))
    blob = (b"SSHSIG" + struct.pack(">I", 1) + string(public_blob(x963)) + string(namespace)
            + string(b"") + string(b"sha512") + string(sig))
    b64 = base64.b64encode(blob).decode()
    lines = [b64[i:i + 70] for i in range(0, len(b64), 70)]
    return "-----BEGIN SSH SIGNATURE-----\n" + "\n".join(lines) + "\n-----END SSH SIGNATURE-----\n"


def load(path):
    return serialization.load_pem_private_key(open(path, "rb").read(), None)


def x963_of(key) -> bytes:
    return key.public_key().public_bytes(serialization.Encoding.X962,
                                         serialization.PublicFormat.UncompressedPoint)


def raw_sign(key, data: bytes) -> bytes:
    r, s = decode_dss_signature(key.sign(data, ec.ECDSA(hashes.SHA256())))
    return r.to_bytes(32, "big") + s.to_bytes(32, "big")


def bundle(payload: bytes, x963: bytes, raw_sig: bytes) -> str:
    return ("-----BEGIN PHILOTIC BUILD APPROVAL-----\n" + payload.decode()
            + armor(x963, raw_sig) + "-----END PHILOTIC BUILD APPROVAL-----\n")


def main(argv):
    if argv[1] == "keygen":
        key = ec.generate_private_key(ec.SECP256R1())
        open(argv[2], "wb").write(key.private_bytes(
            serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8,
            serialization.NoEncryption()))
        line = (f'{PRINCIPAL} namespaces="{NAMESPACE.decode()}" ecdsa-sha2-nistp256 '
                + base64.b64encode(public_blob(x963_of(key))).decode())
        open(argv[3], "a").write(line + "\n")
    elif argv[1] == "bundle":
        key = load(argv[2])
        payload = open(argv[3], "rb").read()
        sys.stdout.write(bundle(payload, x963_of(key), raw_sign(key, signed_data(payload))))
    elif argv[1] == "vector":
        # Fixed key and signature so Swift can check byte-for-byte encoding.
        key = ec.derive_private_key(0x1F2E3D4C5B6A79880123456789ABCDEF0F1E2D3C4B5A69788796A5B4C3D2E1F0,
                                    ec.SECP256R1())
        payload = b"philotic-build-approval/v1\nhost=vps-beacon\n"
        raw = raw_sign(key, signed_data(payload))
        print("x963=" + x963_of(key).hex())
        print("raw=" + raw.hex())
        print("armored=" + base64.b64encode(armor(x963_of(key), raw).encode()).decode())
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv)
