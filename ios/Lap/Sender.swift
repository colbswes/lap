import Foundation
import Observation
import Photos
import UIKit

/// Uploads selected assets to Lap one at a time, then deletes the ones Lap confirmed.
@MainActor @Observable
final class Sender {
    struct Progress: Equatable {
        var done = 0
        var total = 0
        var bytesSent: Int64 = 0
        var bytesTotal: Int64 = 0
    }

    struct Failure: Identifiable {
        let id: String
        let message: String
    }

    enum Phase: Equatable {
        case idle, sending, deleting
    }

    private(set) var phase = Phase.idle
    private(set) var progress = Progress()
    private(set) var failures: [Failure] = []
    var summary: String?

    var deleteAfterSending: Bool {
        didSet { Shared.defaults.set(deleteAfterSending, forKey: "deleteAfterSending") }
    }

    private let connection: Connection
    private var task: Task<Void, Never>?

    init(connection: Connection) {
        self.connection = connection
        deleteAfterSending = Shared.defaults.object(forKey: "deleteAfterSending") as? Bool ?? true
    }

    var isBusy: Bool { phase != .idle }

    func cancel() { task?.cancel() }

    /// Sends assets in the given order; `onSent` gets the IDs Lap confirmed are in Apple Photos.
    func send(_ assets: [PHAsset], library: PhotoLibrary, onSent: @escaping ([String]) -> Void) {
        guard !isBusy, !assets.isEmpty else { return }
        task = Task { await run(assets, library: library, onSent: onSent) }
    }

    private func run(_ assets: [PHAsset], library: PhotoLibrary, onSent: ([String]) -> Void) async {
        failures = []
        summary = nil
        guard let base = await connection.uploadBase() else {
            if case .failed(let message) = connection.status { summary = message }
            return
        }
        phase = .sending
        progress = Progress(total: assets.count)
        UIApplication.shared.isIdleTimerDisabled = true
        let background = UIApplication.shared.beginBackgroundTask(withName: "Send to Lap")
        defer {
            UIApplication.shared.isIdleTimerDisabled = false
            UIApplication.shared.endBackgroundTask(background)
            phase = .idle
        }

        var sent: [String] = []
        var duplicates = 0
        for asset in assets {
            if Task.isCancelled { break }
            do {
                let duplicate = try await Upload.send(asset, to: base, token: connection.token) { [weak self] sent, total in
                    Task { @MainActor in
                        self?.progress.bytesSent = sent
                        self?.progress.bytesTotal = total
                    }
                }
                sent.append(asset.localIdentifier)
                if duplicate { duplicates += 1 }
            } catch is CancellationError {
                break
            } catch {
                failures.append(Failure(id: asset.localIdentifier, message: error.localizedDescription))
            }
            progress.done += 1
            progress.bytesSent = 0
            progress.bytesTotal = 0
        }
        onSent(sent)

        var deleted = false
        if deleteAfterSending, !sent.isEmpty {
            phase = .deleting
            do {
                try await library.delete(sent)
                deleted = true
            } catch {
                // Declining iOS's delete prompt lands here; the photos are already safe in Lap.
            }
        }
        summary = Self.summarize(sent: sent.count, duplicates: duplicates, failed: failures.count,
                                 deleted: deleted, cancelled: Task.isCancelled)
    }

    private static func summarize(sent: Int, duplicates: Int, failed: Int, deleted: Bool, cancelled: Bool) -> String {
        var parts: [String] = []
        let noun = sent == 1 ? "item" : "items"
        if sent > 0 {
            parts.append("Sent \(sent) \(noun) to Apple Photos on your Mac" + (duplicates > 0 ? " (\(duplicates) already there)" : "") + ".")
            if deleted { parts.append("Moved them to Recently Deleted on this iPhone.") }
        }
        if failed > 0 { parts.append("\(failed) failed and stayed on this iPhone.") }
        if cancelled { parts.append("Stopped early.") }
        return parts.isEmpty ? "Nothing was sent." : parts.joined(separator: " ")
    }
}

