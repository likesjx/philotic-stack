// ApproverKey.swift
// The phone's build-approver key: a Secure Enclave P-256 signing key that
// signs only after Face ID. The private key never leaves the Secure Enclave;
// the Keychain holds only its device-bound wrapped blob. Adding or removing a
// face or fingerprint invalidates the key (`.biometryCurrentSet`), so Beacon
// starts refusing it and the user re-enrolls a new one.
//
// Separate from DeviceIdentity's Curve25519 enrollment key, which has another
// job and no biometric gate.

import CryptoKit
import Foundation
import LocalAuthentication
import PhiloticKit
import Security

enum ApproverKeyError: LocalizedError {
    case secureEnclaveUnavailable
    case accessControl
    case cancelled
    case keychain

    var errorDescription: String? {
        switch self {
        case .secureEnclaveUnavailable: "This device has no Secure Enclave, so it can't hold an approver key."
        case .accessControl: "Couldn't set up Face ID protection for the approver key."
        case .cancelled: "Face ID was cancelled. Nothing was signed."
        case .keychain: "Couldn't save the approver key."
        }
    }
}

enum ApproverKey {
    private static let keychainKey = "com.philotic.apple.buildApproverKey"

    static var isSupported: Bool { SecureEnclave.isAvailable }

    /// Every signature needs Face ID (or Touch ID); no passcode fallback.
    private static func accessControl() throws -> SecAccessControl {
        var error: Unmanaged<CFError>?
        guard let control = SecAccessControlCreateWithFlags(
            kCFAllocatorDefault, kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            [.privateKeyUsage, .biometryCurrentSet], &error)
        else { throw ApproverKeyError.accessControl }
        return control
    }

    /// The existing key's public half, without prompting. `nil` if none yet
    /// or if the biometric set changed and the old key is gone.
    static func publicKeyX963() -> Data? {
        guard let blob = KeychainStore.data(forKey: keychainKey),
            let key = try? SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: blob)
        else { return nil }
        return key.publicKey.x963Representation
    }

    /// Creates the key if there is none. Returns its public half.
    @discardableResult
    static func create() throws -> Data {
        if let existing = publicKeyX963() { return existing }
        guard isSupported else { throw ApproverKeyError.secureEnclaveUnavailable }
        let key = try SecureEnclave.P256.Signing.PrivateKey(accessControl: try accessControl())
        guard KeychainStore.set(key.dataRepresentation, forKey: keychainKey) else { throw ApproverKeyError.keychain }
        return key.publicKey.x963Representation
    }

    /// Forgets the key. Beacon refuses it from then on only once root removes
    /// its line; a new key needs a new line.
    static func reset() {
        KeychainStore.remove(forKey: keychainKey)
    }

    /// Line for /etc/philotic/allowed-build-signers.
    static func signersLine(publicKeyX963: Data, now: Date = .now) throws -> String {
        let day = now.formatted(.iso8601.year().month().day().dateSeparator(.omitted))
        return try SSHSignature.allowedSignersLine(
            publicKeyX963: publicKeyX963, principal: BuildApproval.principal,
            namespace: BuildApproval.namespace, comment: "iphone-\(day)")
    }

    /// Asks for Face ID, then signs `payload` as an SSHSIG under `namespace`.
    /// Returns the armored `BEGIN SSH SIGNATURE` block.
    static func sign(payload: Data, namespace: String, reason: String) async throws -> String {
        guard let blob = KeychainStore.data(forKey: keychainKey) else { throw ApproverKeyError.secureEnclaveUnavailable }
        let context = LAContext()
        context.localizedFallbackTitle = ""  // no passcode button
        do {
            _ = try await context.evaluateAccessControl(try accessControl(), operation: .useKeySign, localizedReason: reason)
        } catch {
            throw ApproverKeyError.cancelled
        }
        let key = try SecureEnclave.P256.Signing.PrivateKey(dataRepresentation: blob, authenticationContext: context)
        let toSign = SSHSignature.signedData(message: payload, namespace: namespace)
        let signature = try key.signature(for: toSign)
        return try SSHSignature.armored(
            publicKeyX963: key.publicKey.x963Representation, rawSignature: signature.rawRepresentation,
            namespace: namespace)
    }
}
