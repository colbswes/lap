import SwiftUI

struct SettingsView: View {
    @Environment(Connection.self) private var connection
    @Environment(Sender.self) private var sender
    @Environment(\.dismiss) private var dismiss
    @State private var address = ""
    @State private var token = ""
    @State private var pasteError: String?
    @State private var pairingText = ""

    var body: some View {
        @Bindable var sender = sender
        NavigationStack {
            Form {
                Section {
                    PasteButton(payloadType: String.self) { strings in
                        Task { @MainActor in pair(strings.first ?? "") }
                    }
                    .labelStyle(.titleAndIcon)
                    TextField("Or paste the lap://pair link here", text: $pairingText, axis: .vertical)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.footnote.monospaced())
                        .onChange(of: pairingText) {
                            if !pairingText.isEmpty { pair(pairingText) }
                        }
                    if let pasteError {
                        Text(pasteError).font(.footnote).foregroundStyle(.red)
                    }
                } header: {
                    Text("Pair")
                } footer: {
                    Text("On your Mac, open Lap → Settings → iPhone, turn on Receive photos from iPhone, and click Copy pairing link. Then tap Paste here. This uses Universal Clipboard, so Handoff must be on and both devices signed in to the same Apple Account.")
                }

                Section("Status") {
                    statusRow
                    Button("Test Connection") { Task { await connection.check() } }
                        .disabled(!connection.isPaired || connection.status == .checking)
                }

                Section {
                    Toggle("Delete from iPhone after sending", isOn: $sender.deleteAfterSending)
                } footer: {
                    Text("Only items Lap confirms are in Apple Photos on your Mac are deleted. They go to Recently Deleted for 30 days, and iOS asks you to confirm each time.")
                }

                Section {
                    TextField("http://your-mac.local:47821", text: $address)
                        .keyboardType(.URL)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                    TextField("Token", text: $token)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .font(.body.monospaced())
                    Button("Save") {
                        if let url = URL(string: address.trimmingCharacters(in: .whitespaces)), url.scheme != nil {
                            connection.save(urls: [url], token: token)
                            Task { await connection.check() }
                        }
                    }
                    .disabled(address.isEmpty || token.isEmpty)
                } header: {
                    Text("Enter Manually")
                }
            }
            .navigationTitle("Connect to Lap")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
            .onAppear {
                address = connection.urls.first?.absoluteString ?? ""
                token = connection.token
                if connection.isPaired, connection.status == .unknown { Task { await connection.check() } }
            }
            .onChange(of: connection.urls) {
                address = connection.urls.first?.absoluteString ?? ""
                token = connection.token
            }
        }
    }

    @ViewBuilder
    private var statusRow: some View {
        switch connection.status {
        case .unknown:
            Label(connection.isPaired ? "Not checked yet" : "Not paired", systemImage: "circle.dashed")
        case .checking:
            Label { Text("Checking…") } icon: { ProgressView() }
        case .connected:
            Label("Connected to \(connection.activeURL?.host() ?? "Lap")", systemImage: "checkmark.circle.fill")
                .foregroundStyle(.green)
        case .failed(let message):
            Label(message, systemImage: "xmark.octagon.fill").foregroundStyle(.red)
        }
    }

    private func pair(_ text: String) {
        if connection.pair(withText: text) {
            pasteError = nil
            pairingText = ""
        } else if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            pasteError = "The clipboard is empty. Universal Clipboard may not have synced yet; copy the link on your Mac again and wait a few seconds."
        } else {
            pasteError = "That isn't a Lap pairing link. It starts with “\(text.prefix(40))”."
        }
    }
}
