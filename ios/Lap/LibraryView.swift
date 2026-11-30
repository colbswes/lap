import Photos
import SwiftUI

struct LibraryView: View {
    @Environment(PhotoLibrary.self) private var library
    @Environment(Connection.self) private var connection
    @Environment(Sender.self) private var sender
    @State private var selection: [String] = []
    @State private var showingSettings = false
    @State private var pendingDeletes: [String] = []
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        NavigationStack {
            Group {
                if library.canRead {
                    PhotoGrid(selection: $selection)
                } else {
                    AccessView()
                }
            }
            .navigationTitle(selection.isEmpty ? "Lap" : "\(selection.count) Selected")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    if !selection.isEmpty {
                        Button("Clear") { selection.removeAll() }
                            .disabled(sender.isBusy)
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button { showingSettings = true } label: {
                        Image(systemName: connection.isPaired ? "desktopcomputer" : "exclamationmark.triangle")
                    }
                    .accessibilityLabel("Connection")
                }
            }
            .safeAreaInset(edge: .bottom) { bottomBar }
        }
        .sheet(isPresented: $showingSettings) { SettingsView() }
        .alert("Send to Lap", isPresented: summaryShown) {
            Button("OK") { sender.summary = nil }
        } message: {
            Text(sender.summary ?? "")
        }
        .alert("Remove sent items?", isPresented: pendingShown) {
            Button("Remove from iPhone", role: .destructive) {
                let ids = pendingDeletes
                Task {
                    try? await library.delete(ids)
                    Shared.pendingDeletes = []
                    pendingDeletes = []
                }
            }
            Button("Keep", role: .cancel) {
                Shared.pendingDeletes = []
                pendingDeletes = []
            }
        } message: {
            Text("\(pendingDeletes.count) items you shared to Lap are already in Apple Photos on your Mac.")
        }
        .onAppear {
            if !connection.isPaired { showingSettings = true }
            loadPendingDeletes()
        }
        .onChange(of: scenePhase) { if scenePhase == .active { loadPendingDeletes() } }
    }

    private var pendingShown: Binding<Bool> {
        Binding(get: { !pendingDeletes.isEmpty && sender.summary == nil && library.canRead },
                set: { if !$0 { pendingDeletes = [] } })
    }

    private func loadPendingDeletes() {
        // Only items still in the library; anything already removed is dropped.
        let ids = library.canRead ? library.assets(withIDs: Shared.pendingDeletes).map(\.localIdentifier) : []
        if ids.isEmpty { Shared.pendingDeletes = [] }
        pendingDeletes = ids
    }

    private var summaryShown: Binding<Bool> {
        Binding(get: { sender.summary != nil }, set: { if !$0 { sender.summary = nil } })
    }

    @ViewBuilder
    private var bottomBar: some View {
        if sender.isBusy {
            SendProgressView()
        } else if !selection.isEmpty {
            Button(action: send) {
                Label("Send \(selection.count) to Mac", systemImage: "arrow.up.circle.fill")
                    .font(.headline)
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
            }
            .buttonStyle(.borderedProminent)
            .padding(.horizontal)
            .padding(.bottom, 8)
            .disabled(!connection.isPaired)
        }
    }

    private func send() {
        // Oldest first, so Photos on the Mac receives them in the order they were taken.
        let assets = library.assets(withIDs: selection)
            .sorted { ($0.creationDate ?? .distantPast) < ($1.creationDate ?? .distantPast) }
        sender.send(assets, library: library) { sent in
            let done = Set(sent)
            selection.removeAll { done.contains($0) }
        }
    }
}

private struct SendProgressView: View {
    @Environment(Sender.self) private var sender

    var body: some View {
        let progress = sender.progress
        VStack(spacing: 8) {
            if sender.phase == .deleting {
                Text("Removing sent items from this iPhone…").font(.subheadline)
            } else {
                HStack {
                    Text("Sending \(min(progress.done + 1, progress.total)) of \(progress.total)")
                        .font(.subheadline.monospacedDigit())
                    Spacer()
                    Button("Stop", role: .cancel) { sender.cancel() }
                }
                ProgressView(value: fraction(progress))
            }
        }
        .padding()
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
        .padding(.horizontal)
        .padding(.bottom, 8)
    }

    private func fraction(_ progress: Sender.Progress) -> Double {
        guard progress.total > 0 else { return 0 }
        let current = progress.bytesTotal > 0 ? Double(progress.bytesSent) / Double(progress.bytesTotal) : 0
        return min(1, (Double(progress.done) + current) / Double(progress.total))
    }
}

private struct AccessView: View {
    @Environment(PhotoLibrary.self) private var library

    var body: some View {
        ContentUnavailableView {
            Label("Photos Access", systemImage: "photo.on.rectangle")
        } description: {
            Text("Lap needs full access to show your photos and remove the ones you've sent.")
        } actions: {
            if library.status == .notDetermined {
                Button("Allow Access") { Task { await library.requestAccess() } }
                    .buttonStyle(.borderedProminent)
            } else {
                Button("Open Settings") {
                    if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
                }
                .buttonStyle(.borderedProminent)
            }
        }
    }
}
