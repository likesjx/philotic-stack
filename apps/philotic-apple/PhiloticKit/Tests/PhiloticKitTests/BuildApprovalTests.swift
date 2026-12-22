// BuildApprovalTests.swift
// The fixed vector below was produced by
// scripts/beacon-build-approval/tests/sshsig_p256.py `vector` and checked with
// OpenSSH 9.6 `ssh-keygen -Y verify` and `ssh-keygen -l`. Matching it
// byte-for-byte means Beacon's verifier accepts what the phone writes.

import CryptoKit
import XCTest

@testable import PhiloticKit

final class BuildApprovalTests: XCTestCase {
    private let vectorX963 = Data(hex:
        "04f5fefb17a362539c27799c6317ae4fcf645089a43fb58dedc6207dd0fa1324831503ac001a12d5a5c428915edf82a24e8c1f4cbcef039c940bdc9b7dfae15972")
    private let vectorRaw = Data(hex:
        "d9c1f441c88894ef61db054a97dba04a2046abeed29abe3749f5611363bce1560ad4648192763c4d8bd6534ba1201480672aa217a1faf3f420488c5bc65de2d8")
    private let vectorArmored = """
        -----BEGIN SSH SIGNATURE-----
        U1NIU0lHAAAAAQAAAGgAAAATZWNkc2Etc2hhMi1uaXN0cDI1NgAAAAhuaXN0cDI1NgAAAE
        EE9f77F6NiU5wneZxjF65Pz2RQiaQ/tY3txiB90PoTJIMVA6wAGhLVpcQokV7fgqJOjB9M
        vO8DnJQL3Jt9+uFZcgAAAA5waGlsb3RpYy1idWlsZAAAAAAAAAAGc2hhNTEyAAAAZAAAAB
        NlY2RzYS1zaGEyLW5pc3RwMjU2AAAASQAAACEA2cH0QciIlO9h2wVKl9ugSiBGq+7Smr43
        SfVhE2O84VYAAAAgCtRkgZJ2PE2L1lNLoSAUgGcqoheh+vP0IEiMW8Zd4tg=
        -----END SSH SIGNATURE-----

        """
    private let sha = String(repeating: "ab", count: 32)
    private let nonce = String(repeating: "0f", count: 16)

    func testArmoredMatchesOpenSSHVector() throws {
        let armored = try SSHSignature.armored(
            publicKeyX963: vectorX963, rawSignature: vectorRaw, namespace: BuildApproval.namespace)
        XCTAssertEqual(armored, vectorArmored)
    }

    func testVectorSignatureVerifiesOverSignedData() throws {
        let message = Data("philotic-build-approval/v1\nhost=vps-beacon\n".utf8)
        let key = try P256.Signing.PublicKey(x963Representation: vectorX963)
        let sig = try P256.Signing.ECDSASignature(rawRepresentation: vectorRaw)
        XCTAssertTrue(key.isValidSignature(sig, for: SSHSignature.signedData(message: message, namespace: "philotic-build")))
        XCTAssertFalse(key.isValidSignature(sig, for: SSHSignature.signedData(message: message, namespace: "philotic-owner-approval")))
    }

    func testFingerprintAndSignersLineMatchSSHKeygen() throws {
        XCTAssertEqual(
            try SSHSignature.fingerprint(publicKeyX963: vectorX963),
            "SHA256:cGTgw4f8mQWjy6G9pHXvCALHmJexTmk+BQnn6INTOvw")
        XCTAssertEqual(
            try SSHSignature.allowedSignersLine(
                publicKeyX963: vectorX963, principal: BuildApproval.principal,
                namespace: BuildApproval.namespace, comment: "iphone-20261222"),
            "beacon-build-approver namespaces=\"philotic-build\" ecdsa-sha2-nistp256 "
                + "AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBPX++xejYlOcJ3mcYxeuT89kUImkP7WN7cYgfdD6EySDFQOsABoS1aXEKJFe34KiTowfTLzvA5yUC9ybffrhWXI="
                + " iphone-20261222")
    }

    func testRoundTripWithSoftwareKey() throws {
        let key = P256.Signing.PrivateKey()
        let request = try XCTUnwrap(BuildApprovalRequest(
            host: "vps-beacon", name: "aiua-60fc8ceb", sha256: sha, size: 4096, uploader: "deploy", nonce: nonce))
        let payload = BuildApproval.payload(for: request, issuedAt: Date(timeIntervalSince1970: 1_797_900_000.9))
        let raw = try key.signature(for: SSHSignature.signedData(message: payload, namespace: BuildApproval.namespace))
            .rawRepresentation
        let armored = try SSHSignature.armored(
            publicKeyX963: key.publicKey.x963Representation, rawSignature: raw, namespace: BuildApproval.namespace)
        let bundle = BuildApproval.bundle(payload: payload, armoredSignature: armored)
        XCTAssertTrue(bundle.hasPrefix("-----BEGIN PHILOTIC BUILD APPROVAL-----\nphilotic-build-approval/v1\n"))
        XCTAssertTrue(bundle.contains("expires=1797900600\n-----BEGIN SSH SIGNATURE-----\n"))
        XCTAssertTrue(bundle.hasSuffix("-----END SSH SIGNATURE-----\n-----END PHILOTIC BUILD APPROVAL-----\n"))
    }

    func testPayloadIsExactNineLines() throws {
        let request = try XCTUnwrap(BuildApprovalRequest(
            host: "vps-beacon", name: "aiua-60fc8ceb", sha256: sha, size: 4096, uploader: "deploy", nonce: nonce))
        let text = String(decoding: BuildApproval.payload(for: request, issuedAt: Date(timeIntervalSince1970: 100)), as: UTF8.self)
        XCTAssertEqual(text, """
            philotic-build-approval/v1
            host=vps-beacon
            name=aiua-60fc8ceb
            sha256=\(sha)
            size=4096
            uploader=deploy
            nonce=\(nonce)
            issued=100
            expires=700

            """)
    }

    func testParsesApprovalLink() throws {
        let url = try XCTUnwrap(URL(string:
            "com.philotic.apple.ios://approve-build?v=1&host=vps-beacon&name=aiua-60fc8ceb&sha256=\(sha)&size=4096&uploader=deploy&nonce=\(nonce)"))
        let request = try XCTUnwrap(BuildApprovalRequest(url: url))
        XCTAssertEqual(request.name, "aiua-60fc8ceb")
        XCTAssertEqual(request.size, 4096)
        XCTAssertEqual(request.groupedHash.split(separator: " ").count, 8)
    }

    func testRejectsBadLinks() {
        let base = "com.philotic.apple.ios://approve-build?v=1&host=vps-beacon&name=aiua&sha256=\(sha)&size=1&uploader=deploy&nonce=\(nonce)"
        let bad = [
            base.replacingOccurrences(of: "v=1", with: "v=2"),
            base.replacingOccurrences(of: "approve-build", with: "sign-in"),
            base + "&extra=1",
            base + "&name=other",
            base.replacingOccurrences(of: "&uploader=deploy", with: ""),
            base.replacingOccurrences(of: "name=aiua", with: "name=a%3Bb"),
            base.replacingOccurrences(of: "name=aiua", with: "name=a%0Ab"),
            base.replacingOccurrences(of: "sha256=\(sha)", with: "sha256=\(sha.uppercased())"),
            base.replacingOccurrences(of: "nonce=\(nonce)", with: "nonce=abc"),
            base.replacingOccurrences(of: "size=1", with: "size=-1"),
            base.replacingOccurrences(of: "size=1", with: "size=1234567890123456"),
        ]
        for text in bad {
            XCTAssertNil(URL(string: text).flatMap(BuildApprovalRequest.init(url:)), text)
        }
    }
}

extension Data {
    fileprivate init(hex: String) {
        var bytes: [UInt8] = []
        var index = hex.startIndex
        while index < hex.endIndex {
            let next = hex.index(index, offsetBy: 2)
            bytes.append(UInt8(hex[index..<next], radix: 16)!)
            index = next
        }
        self.init(bytes)
    }
}
