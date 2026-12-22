// BuildApproval.swift
// Phone-side half of Beacon build approvals: parse the approval link, build
// the exact nine-line approval text, and wrap a raw P-256 signature in an
// OpenSSH SSHSIG envelope so Beacon can check it with `ssh-keygen -Y verify`.
//
// The matching server check is scripts/beacon-build-approval/
// philotic-verify-build-approval; its tests use tests/sshsig_p256.py, which
// encodes the same bytes in Python. Keep the three in step.
//
// Pure value code: no Keychain, no Secure Enclave, no network. The app's
// ApproverKey supplies the raw signature.

import CryptoKit
import Foundation

/// One build waiting for approval, as carried by
/// `com.philotic.apple.ios://approve-build?v=1&host=…&name=…&sha256=…&size=…&uploader=…&nonce=…`.
/// The link is untrusted transport: the phone signs what it shows, and Beacon
/// re-checks the real file's hash and size.
public struct BuildApprovalRequest: Equatable, Hashable, Identifiable, Sendable {
    public let host: String
    public let name: String
    public let sha256: String
    public let size: UInt64
    public let uploader: String
    public let nonce: String

    public var id: String { nonce }

    public static let urlHost = "approve-build"

    public init?(host: String, name: String, sha256: String, size: UInt64, uploader: String, nonce: String) {
        guard Self.isIdentifier(host), Self.isIdentifier(name), Self.isIdentifier(uploader),
            Self.isLowerHex(sha256, count: 64), Self.isLowerHex(nonce, count: 32),
            size <= 999_999_999_999_999
        else { return nil }
        self.host = host
        self.name = name
        self.sha256 = sha256
        self.size = size
        self.uploader = uploader
        self.nonce = nonce
    }

    /// Parses an approval link. Any unknown, missing or repeated field makes
    /// the whole link invalid.
    public init?(url: URL) {
        guard let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
            parts.host == Self.urlHost, parts.path.isEmpty || parts.path == "/",
            let items = parts.queryItems
        else { return nil }
        var fields: [String: String] = [:]
        for item in items {
            guard let value = item.value, fields[item.name] == nil else { return nil }
            fields[item.name] = value
        }
        let expected: Set = ["v", "host", "name", "sha256", "size", "uploader", "nonce"]
        guard Set(fields.keys) == expected, fields["v"] == "1",
            let sizeText = fields["size"], !sizeText.isEmpty, sizeText.count <= 15,
            sizeText.allSatisfy({ $0.isASCII && $0.isNumber }), let size = UInt64(sizeText)
        else { return nil }
        self.init(
            host: fields["host"]!, name: fields["name"]!, sha256: fields["sha256"]!,
            size: size, uploader: fields["uploader"]!, nonce: fields["nonce"]!)
    }

    /// The hash split into groups of eight for reading on screen.
    public var groupedHash: String {
        stride(from: 0, to: sha256.count, by: 8).map { offset in
            let start = sha256.index(sha256.startIndex, offsetBy: offset)
            let end = sha256.index(start, offsetBy: 8, limitedBy: sha256.endIndex) ?? sha256.endIndex
            return String(sha256[start..<end])
        }.joined(separator: " ")
    }

    static func isIdentifier(_ s: String) -> Bool {
        (1...128).contains(s.utf8.count) && s.utf8.allSatisfy { byte in
            (byte >= 0x30 && byte <= 0x39) || (byte >= 0x41 && byte <= 0x5A)
                || (byte >= 0x61 && byte <= 0x7A) || byte == 0x2E || byte == 0x5F || byte == 0x2D
        }
    }

    static func isLowerHex(_ s: String, count: Int) -> Bool {
        s.utf8.count == count && s.utf8.allSatisfy { ($0 >= 0x30 && $0 <= 0x39) || ($0 >= 0x61 && $0 <= 0x66) }
    }
}

public enum BuildApproval {
    /// SSHSIG namespace Beacon verifies under. A cross-hotel owner approval
    /// uses a different namespace, so neither can stand in for the other.
    public static let namespace = "philotic-build"
    /// Principal name in /etc/philotic/allowed-build-signers.
    public static let principal = "beacon-build-approver"
    /// How long a signed approval stays valid. Beacon accepts at most 900 s.
    public static let lifetime: TimeInterval = 600

    public static let beginMarker = "-----BEGIN PHILOTIC BUILD APPROVAL-----"
    public static let endMarker = "-----END PHILOTIC BUILD APPROVAL-----"

    /// The exact bytes the phone signs: nine LF-terminated lines, fixed order.
    public static func payload(for request: BuildApprovalRequest, issuedAt: Date) -> Data {
        let issued = Int64(issuedAt.timeIntervalSince1970.rounded(.down))
        let expires = issued + Int64(lifetime)
        let lines = [
            "philotic-build-approval/v1",
            "host=\(request.host)",
            "name=\(request.name)",
            "sha256=\(request.sha256)",
            "size=\(request.size)",
            "uploader=\(request.uploader)",
            "nonce=\(request.nonce)",
            "issued=\(issued)",
            "expires=\(expires)",
        ]
        return Data(lines.map { $0 + "\n" }.joined().utf8)
    }

    /// The text block the user pastes back: payload plus SSH signature.
    public static func bundle(payload: Data, armoredSignature: String) -> String {
        beginMarker + "\n" + String(decoding: payload, as: UTF8.self) + armoredSignature + endMarker + "\n"
    }
}

/// OpenSSH signature encoding (PROTOCOL.sshsig) for `ecdsa-sha2-nistp256` keys.
public enum SSHSignature {
    public static let keyType = "ecdsa-sha2-nistp256"
    public static let hashAlgorithm = "sha512"

    public enum EncodingError: Error, Equatable {
        case badPublicKey
        case badSignature
    }

    /// The bytes the key signs (ECDSA with SHA-256 over these, which is what
    /// `SecureEnclave.P256.Signing.PrivateKey.signature(for:)` does).
    public static func signedData(message: Data, namespace: String) -> Data {
        var out = Data("SSHSIG".utf8)
        out.appendSSHString(Data(namespace.utf8))
        out.appendSSHString(Data())
        out.appendSSHString(Data(hashAlgorithm.utf8))
        out.appendSSHString(Data(SHA512.hash(data: message)))
        return out
    }

    /// SSH wire form of the public key, from its 65-byte X9.63 form.
    public static func publicKeyBlob(x963: Data) throws -> Data {
        guard x963.count == 65, x963.first == 0x04 else { throw EncodingError.badPublicKey }
        var out = Data()
        out.appendSSHString(Data(keyType.utf8))
        out.appendSSHString(Data("nistp256".utf8))
        out.appendSSHString(x963)
        return out
    }

    /// `-----BEGIN SSH SIGNATURE-----` block, lines of 70 characters, with a
    /// trailing newline, matching `ssh-keygen -Y sign`.
    public static func armored(publicKeyX963: Data, rawSignature: Data, namespace: String) throws -> String {
        guard rawSignature.count == 64 else { throw EncodingError.badSignature }
        var mpints = Data()
        mpints.appendSSHMPInt(rawSignature.prefix(32))
        mpints.appendSSHMPInt(rawSignature.suffix(32))
        var sig = Data()
        sig.appendSSHString(Data(keyType.utf8))
        sig.appendSSHString(mpints)

        var blob = Data("SSHSIG".utf8)
        blob.appendUInt32(1)
        blob.appendSSHString(try publicKeyBlob(x963: publicKeyX963))
        blob.appendSSHString(Data(namespace.utf8))
        blob.appendSSHString(Data())
        blob.appendSSHString(Data(hashAlgorithm.utf8))
        blob.appendSSHString(sig)

        let b64 = blob.base64EncodedString()
        var lines: [String] = []
        var index = b64.startIndex
        while index < b64.endIndex {
            let end = b64.index(index, offsetBy: 70, limitedBy: b64.endIndex) ?? b64.endIndex
            lines.append(String(b64[index..<end]))
            index = end
        }
        return "-----BEGIN SSH SIGNATURE-----\n" + lines.joined(separator: "\n") + "\n-----END SSH SIGNATURE-----\n"
    }

    /// One line for an OpenSSH allowed-signers file.
    public static func allowedSignersLine(
        publicKeyX963: Data, principal: String, namespace: String, comment: String
    ) throws -> String {
        let key = try publicKeyBlob(x963: publicKeyX963).base64EncodedString()
        return "\(principal) namespaces=\"\(namespace)\" \(keyType) \(key) \(comment)"
    }

    /// `SHA256:…` fingerprint, the form `ssh-keygen -l` prints.
    public static func fingerprint(publicKeyX963: Data) throws -> String {
        let digest = Data(SHA256.hash(data: try publicKeyBlob(x963: publicKeyX963)))
        let b64 = digest.base64EncodedString().replacingOccurrences(of: "=", with: "")
        return "SHA256:" + b64
    }
}

extension Data {
    fileprivate mutating func appendUInt32(_ value: UInt32) {
        append(contentsOf: [UInt8(value >> 24 & 0xFF), UInt8(value >> 16 & 0xFF), UInt8(value >> 8 & 0xFF), UInt8(value & 0xFF)])
    }

    fileprivate mutating func appendSSHString(_ bytes: Data) {
        appendUInt32(UInt32(bytes.count))
        append(bytes)
    }

    /// Positive big-endian integer: leading zeros stripped, one zero byte
    /// added back when the top bit is set.
    fileprivate mutating func appendSSHMPInt<D: Collection>(_ bytes: D) where D.Element == UInt8 {
        var value = Array(bytes.drop(while: { $0 == 0 }))
        if let first = value.first, first & 0x80 != 0 { value.insert(0, at: 0) }
        appendSSHString(Data(value))
    }
}
