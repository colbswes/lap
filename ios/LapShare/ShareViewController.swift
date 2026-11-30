import Photos
import SwiftUI
import UIKit

/// Share-sheet entry point: Photos → Share → Lap.
final class ShareViewController: UIViewController {
    private var model: ShareModel!

    override func viewDidLoad() {
        super.viewDidLoad()
        let providers = (extensionContext?.inputItems as? [NSExtensionItem] ?? [])
            .flatMap { $0.attachments ?? [] }
        model = ShareModel(providers: providers) { [weak self] in
            self?.extensionContext?.completeRequest(returningItems: nil)
        }
        let host = UIHostingController(rootView: ShareView().environment(model))
        addChild(host)
        host.view.frame = view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(host.view)
        host.didMove(toParent: self)
        model.start()
    }
}

@MainActor @Observable
final class ShareModel {
    enum Phase: Equatable { case preparing, sending, deleting, done }

    struct Row: Identifiable {
        let id = UUID()
        let label: String
        var status: String
    }

    private(set) var phase = Phase.preparing
    private(set) var rows: [Row] = []
    private(set) var done = 0
    private(set) var headline = "Getting photos ready…"
    private(set) var detail: String?
    private(set) var failed = false

    private let providers: [NSItemProvider]
    private let close: () -> Void
    private var task: Task<Void, Never>?

    init(providers: [NSItemProvider], close: @escaping () -> Void) {
        self.providers = providers
        self.close = close
    }

    var total: Int { providers.count }

    func cancel() {
        task?.cancel()
        close()
    }

    func finish() { close() }

    func start() {
        task = Task { await run() }
    }

    private func run() async {
        let connection = Connection()
        guard connection.isPaired else {
            finishWith("Lap isn't paired", "Open the Lap app and connect it to your Mac first.", failed: true)
            return
        }
        guard await authorized() else {
            finishWith("Photos access needed", "Open the Lap app and allow full access to your photos.", failed: true)
            return
        }
        guard let base = await connection.uploadBase() else {
            if case .failed(let message) = connection.status {
                finishWith("Can't reach your Mac", message, failed: true)
            } else {
                finishWith("Can't reach your Mac", "Make sure Lap is open on your Mac and on the same Wi-Fi.", failed: true)
            }
            return
        }

        let workDir = FileManager.default.temporaryDirectory.appending(path: "share-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: workDir) }

        phase = .sending
        var sentIDs: [String] = []
        var failures = 0
        var unmatched = 0
        for (index, provider) in providers.enumerated() {
            if Task.isCancelled { break }
            headline = "Sending \(index + 1) of \(total)"
            let resolved = await AssetResolver.resolve(provider, workDir: workDir)
            rows.append(Row(label: resolved.asset?.creationDate?.formatted(date: .abbreviated, time: .shortened) ?? "Item \(index + 1)",
                            status: resolved.how))
            do {
                if let asset = resolved.asset {
                    _ = try await Upload.send(asset, to: base, token: connection.token) { _, _ in }
                    sentIDs.append(asset.localIdentifier)
                    rows[rows.count - 1].status += " · sent"
                } else if let file = resolved.fallbackFile {
                    _ = try await Upload.sendFile(file, to: base, token: connection.token)
                    unmatched += 1
                    rows[rows.count - 1].status += " · sent as shared file, not deleted"
                } else {
                    failures += 1
                    rows[rows.count - 1].status += " · skipped"
                }
            } catch {
                failures += 1
                rows[rows.count - 1].status += " · \(error.localizedDescription)"
            }
            done = index + 1
        }

        var deleteNote = ""
        let deleteAfterSending = Shared.defaults.object(forKey: "deleteAfterSending") as? Bool ?? true
        if deleteAfterSending, !sentIDs.isEmpty {
            phase = .deleting
            headline = "Removing from this iPhone…"
            do {
                let assets = PHAsset.fetchAssets(withLocalIdentifiers: sentIDs, options: nil)
                try await PHPhotoLibrary.shared().performChanges { PHAssetChangeRequest.deleteAssets(assets) }
                deleteNote = " Moved to Recently Deleted."
            } catch {
                // Declined, or iOS wouldn't prompt from the share sheet: let the app ask later.
                Shared.pendingDeletes += sentIDs
                deleteNote = " Open Lap to remove them from this iPhone."
            }
        }

        let sentCount = sentIDs.count + unmatched
        var text = "\(sentCount) of \(total) sent to Apple Photos on your Mac.\(deleteNote)"
        if unmatched > 0 { text += " \(unmatched) couldn't be matched to your library, so they weren't deleted." }
        if failures > 0 { text += " \(failures) failed." }
        finishWith(failures == 0 ? "Sent to Lap" : "Some items didn't send", text, failed: failures > 0)

        if failures == 0 && unmatched == 0 && !deleteNote.contains("Open Lap") {
            try? await Task.sleep(for: .seconds(1.5))
            close()
        }
    }

    private func finishWith(_ headline: String, _ detail: String, failed: Bool) {
        self.headline = headline
        self.detail = detail
        self.failed = failed
        phase = .done
    }

    private func authorized() async -> Bool {
        var status = PHPhotoLibrary.authorizationStatus(for: .readWrite)
        if status == .notDetermined { status = await PHPhotoLibrary.requestAuthorization(for: .readWrite) }
        return status == .authorized || status == .limited
    }
}

struct ShareView: View {
    @Environment(ShareModel.self) private var model
    @State private var showDetails = false

    var body: some View {
        NavigationStack {
            VStack(spacing: 16) {
                Image(systemName: icon)
                    .font(.system(size: 44))
                    .foregroundStyle(model.failed ? Color.orange : Color.accentColor)
                    .symbolEffect(.pulse, isActive: model.phase != .done)
                Text(model.headline).font(.headline)
                if model.phase == .sending, model.total > 0 {
                    ProgressView(value: Double(model.done), total: Double(model.total))
                }
                if let detail = model.detail {
                    Text(detail).font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center)
                }
                if !model.rows.isEmpty {
                    DisclosureGroup("Details", isExpanded: $showDetails) {
                        ForEach(model.rows) { row in
                            VStack(alignment: .leading) {
                                Text(row.label).font(.caption.weight(.semibold))
                                Text(row.status).font(.caption2).foregroundStyle(.secondary)
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                    .font(.footnote)
                }
                Spacer()
            }
            .padding()
            .navigationTitle("Lap")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if model.phase != .done { Button("Cancel") { model.cancel() } }
                }
                ToolbarItem(placement: .confirmationAction) {
                    if model.phase == .done { Button("Done") { model.finish() } }
                }
            }
        }
    }

    private var icon: String {
        switch model.phase {
        case .done: model.failed ? "exclamationmark.triangle.fill" : "checkmark.circle.fill"
        case .deleting: "trash.circle.fill"
        default: "arrow.up.circle.fill"
        }
    }
}
