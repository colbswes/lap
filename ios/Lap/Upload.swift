import Foundation
import Photos

/// One asset → one request. A Live Photo sends its still then its paired video,
/// with `X-Lap-Photo-Length` marking the split, so Lap can recreate the pair.
enum Upload {
    struct Failed: LocalizedError {
        let errorDescription: String?
    }

    static func send(_ asset: PHAsset, to base: URL, token: String,
                     progress: @escaping @Sendable (Int64, Int64) -> Void) async throws -> Bool {
        let resources = PHAssetResource.assetResources(for: asset)
        func pick(_ types: [PHAssetResourceType]) -> PHAssetResource? {
            types.lazy.compactMap { type in resources.first { $0.type == type } }.first
        }

        let primary: PHAssetResource?
        var paired: PHAssetResource?
        let originalName: String?
        if asset.mediaType == .video {
            primary = pick([.fullSizeVideo, .video])
            originalName = pick([.video])?.originalFilename
        } else {
            primary = pick([.fullSizePhoto, .photo])
            originalName = pick([.photo])?.originalFilename
            if asset.mediaSubtypes.contains(.photoLive) {
                // Keep the still and motion from the same rendition so their identifiers match.
                paired = primary?.type == .fullSizePhoto
                    ? pick([.fullSizePairedVideo, .pairedVideo])
                    : pick([.pairedVideo])
            }
        }
        guard let primary else { throw Failed(errorDescription: "This item has no original file.") }

        let body = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: body) }
        guard FileManager.default.createFile(atPath: body.path(), contents: nil) else {
            throw Failed(errorDescription: "Couldn't create a temporary file.")
        }
        let handle = try FileHandle(forWritingTo: body)
        let photoLength: Int64
        do {
            photoLength = try await write(primary, to: handle)
            if let paired { _ = try await write(paired, to: handle) }
            try handle.close()
        } catch {
            try? handle.close()
            throw error
        }

        var request = URLRequest(url: base.appending(path: "import"), timeoutInterval: 120)
        request.httpMethod = "POST"
        request.setValue(token, forHTTPHeaderField: "X-Lap-Token")
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        let name = originalName ?? primary.originalFilename
        request.setValue(name.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(.init(charactersIn: "._-"))),
                         forHTTPHeaderField: "X-Filename")
        if paired != nil {
            request.setValue(String(photoLength), forHTTPHeaderField: "X-Lap-Photo-Length")
        }

        let delegate = ProgressDelegate(progress)
        let (data, response) = try await URLSession.shared.upload(for: request, fromFile: body, delegate: delegate)
        let code = (response as? HTTPURLResponse)?.statusCode ?? 0
        let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        guard code == 200, json?["ok"] as? Bool == true else {
            let reason = json?["error"] as? String ?? "HTTP \(code)"
            throw Failed(errorDescription: "Lap couldn't add this item: \(reason)")
        }
        return json?["duplicate"] as? Bool == true
    }

    /// Streams one resource into the handle (downloading from iCloud if needed); returns bytes written.
    private static func write(_ resource: PHAssetResource, to handle: FileHandle) async throws -> Int64 {
        let options = PHAssetResourceRequestOptions()
        options.isNetworkAccessAllowed = true
        let counter = ByteCounter()
        try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
            PHAssetResourceManager.default().requestData(for: resource, options: options) { chunk in
                handle.write(chunk)
                counter.add(chunk.count)
            } completionHandler: { error in
                if let error { continuation.resume(throwing: error) } else { continuation.resume() }
            }
        }
        return counter.total
    }
}

private final class ByteCounter: @unchecked Sendable {
    private let lock = NSLock()
    private var value: Int64 = 0
    func add(_ count: Int) { lock.withLock { value += Int64(count) } }
    var total: Int64 { lock.withLock { value } }
}

private final class ProgressDelegate: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    let report: @Sendable (Int64, Int64) -> Void
    init(_ report: @escaping @Sendable (Int64, Int64) -> Void) { self.report = report }
    func urlSession(_ session: URLSession, task: URLSessionTask, didSendBodyData bytesSent: Int64,
                    totalBytesSent: Int64, totalBytesExpectedToSend: Int64) {
        report(totalBytesSent, totalBytesExpectedToSend)
    }
}

extension Upload {
    /// Sends a plain file (used when a shared item can't be matched to a library asset).
    static func sendFile(_ file: URL, to base: URL, token: String) async throws -> Bool {
        var request = URLRequest(url: base.appending(path: "import"), timeoutInterval: 120)
        request.httpMethod = "POST"
        request.setValue(token, forHTTPHeaderField: "X-Lap-Token")
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        request.setValue(file.lastPathComponent.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(.init(charactersIn: "._-"))),
                         forHTTPHeaderField: "X-Filename")
        let (data, response) = try await URLSession.shared.upload(for: request, fromFile: file)
        let code = (response as? HTTPURLResponse)?.statusCode ?? 0
        let json = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        guard code == 200, json?["ok"] as? Bool == true else {
            throw Failed(errorDescription: "Lap couldn't add this item: \(json?["error"] as? String ?? "HTTP \(code)")")
        }
        return json?["duplicate"] as? Bool == true
    }
}
