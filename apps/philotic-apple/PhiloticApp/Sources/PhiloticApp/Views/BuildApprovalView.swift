// BuildApprovalView.swift
// Sheet for one Beacon build approval: show what will be approved, sign with
// Face ID, then hand back the approval block to paste into chat. Also the
// Settings section that shows and enrolls the approver key.

import PhiloticKit
import SwiftUI

#if os(iOS)
import UIKit
#else
import AppKit
#endif

private func copyToClipboard(_ text: String) {
    #if os(iOS)
    UIPasteboard.general.string = text
    #else
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(text, forType: .string)
    #endif
}

struct BuildApprovalView: View {
    let request: BuildApprovalRequest
    @Environment(\.dismiss) private var dismiss
    @State private var bundle: String?
    @State private var error: String?
    @State private var signing = false

    var body: some View {
        Form {
            Section("Approve this build?") {
                LabeledContent("Host", value: request.host)
                LabeledContent("Build", value: request.name)
                LabeledContent("Size", value: ByteCountFormatter.string(fromByteCount: Int64(request.size), countStyle: .file))
                LabeledContent("Uploaded by", value: request.uploader)
                VStack(alignment: .leading, spacing: 4) {
                    Text("SHA-256").font(.caption).foregroundStyle(.secondary)
                    Text(request.groupedHash).font(.system(.footnote, design: .monospaced)).textSelection(.enabled)
                }
            }
            if let bundle {
                Section {
                    Text("Signed and copied. Paste it back into the chat so the install can go ahead. It works once, for the next 10 minutes.")
                    ShareLink(item: bundle) { Label("Share approval", systemImage: "square.and.arrow.up") }
                    Button("Copy again") { copyToClipboard(bundle) }
                }
            } else if ApproverKey.publicKeyX963() == nil {
                Section {
                    Text("This phone has no approver key yet. Set one up in Settings, under Build approvals, and have it enrolled on \(request.host).")
                }
            } else {
                Section {
                    Button(signing ? "Waiting for Face ID…" : "Approve with Face ID") { Task { await approve() } }
                        .disabled(signing)
                    Button("Decline", role: .cancel) { dismiss() }
                }
            }
            if let error {
                Section { Text(error).foregroundStyle(.red).font(.caption) }
            }
        }
        .navigationTitle("Build approval")
    }

    private func approve() async {
        signing = true
        defer { signing = false }
        do {
            let payload = BuildApproval.payload(for: request, issuedAt: .now)
            let signature = try await ApproverKey.sign(
                payload: payload, namespace: BuildApproval.namespace,
                reason: "Approve install of \(request.name) on \(request.host)")
            let text = BuildApproval.bundle(payload: payload, armoredSignature: signature)
            copyToClipboard(text)
            bundle = text
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }
}

/// Settings section: create the approver key and copy its signers line.
struct ApproverKeySection: View {
    @State private var publicKey: Data? = ApproverKey.publicKeyX963()
    @State private var error: String?
    @State private var confirmReset = false

    var body: some View {
        Section {
            if let publicKey,
                let line = try? ApproverKey.signersLine(publicKeyX963: publicKey),
                let fingerprint = try? SSHSignature.fingerprint(publicKeyX963: publicKey)
            {
                LabeledContent("Fingerprint") {
                    Text(fingerprint).font(.system(.caption, design: .monospaced)).textSelection(.enabled)
                }
                Button("Copy signers line") { copyToClipboard(line) }
                Button("Reset approver key", role: .destructive) { confirmReset = true }
                    .confirmationDialog("Make a new approver key?", isPresented: $confirmReset) {
                        Button("Reset key", role: .destructive) {
                            ApproverKey.reset()
                            self.publicKey = nil
                        }
                    } message: {
                        Text("Approvals from the old key keep working until its line is removed on the server. The new key needs a new line.")
                    }
            } else if ApproverKey.isSupported {
                Button("Set up approver key") {
                    do { publicKey = try ApproverKey.create(); error = nil }
                    catch { self.error = error.localizedDescription }
                }
            } else {
                Text("This device can't hold an approver key.")
            }
            if let error { Text(error).foregroundStyle(.red).font(.caption) }
        } header: {
            Text("Build approvals")
        } footer: {
            Text("Approves server builds with Face ID. The key never leaves this phone. To enroll it, send the signers line to the server's admin and compare the fingerprint they read back.")
        }
    }
}
