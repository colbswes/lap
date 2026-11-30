import ImageIO
import Photos
import UniformTypeIdentifiers

/// Works out which library asset a shared item came from, so it can be sent
/// at full fidelity (original + Live Photo motion) and deleted afterwards.
enum AssetResolver {
    struct Resolved {
        let asset: PHAsset?
        /// The file Photos handed over, used only when no asset matches.
        let fallbackFile: URL?
        let how: String
    }

    static func resolve(_ provider: NSItemProvider, workDir: URL) async -> Resolved {
        // Live Photos: the resources carry the source asset's identifier.
        if provider.canLoadObject(ofClass: PHLivePhoto.self),
           let live = try? await loadLivePhoto(provider) {
            let resources = PHAssetResource.assetResources(for: live)
            if let id = resources.lazy.compactMap({ $0.assetLocalIdentifier }).first(where: { !$0.isEmpty }),
               let asset = PHAsset.fetchAssets(withLocalIdentifiers: [id], options: nil).firstObject {
                return Resolved(asset: asset, fallbackFile: nil, how: "live photo id")
            }
        }

        let type = provider.hasItemConformingToTypeIdentifier(UTType.movie.identifier) ? UTType.movie : UTType.image
        guard let file = try? await copyFile(provider, type: type, to: workDir) else {
            return Resolved(asset: nil, fallbackFile: nil, how: "no file (\(provider.registeredTypeIdentifiers.joined(separator: ", ")))")
        }
        if let asset = match(file: file, video: type == .movie) {
            return Resolved(asset: asset, fallbackFile: file, how: "matched \(file.lastPathComponent)")
        }
        return Resolved(asset: nil, fallbackFile: file, how: "unmatched \(file.lastPathComponent)")
    }

    private static func loadLivePhoto(_ provider: NSItemProvider) async throws -> PHLivePhoto? {
        try await withCheckedThrowingContinuation { continuation in
            provider.loadObject(ofClass: PHLivePhoto.self) { object, error in
                if let error { continuation.resume(throwing: error) } else { continuation.resume(returning: object as? PHLivePhoto) }
            }
        }
    }

    private static func copyFile(_ provider: NSItemProvider, type: UTType, to dir: URL) async throws -> URL {
        try await withCheckedThrowingContinuation { continuation in
            provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, error in
                guard let url else {
                    continuation.resume(throwing: error ?? CocoaError(.fileNoSuchFile))
                    return
                }
                // The provided file is deleted when this handler returns.
                let copy = dir.appending(path: UUID().uuidString).appending(path: url.lastPathComponent)
                do {
                    try FileManager.default.createDirectory(at: copy.deletingLastPathComponent(), withIntermediateDirectories: true)
                    try FileManager.default.copyItem(at: url, to: copy)
                    continuation.resume(returning: copy)
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    /// Matches on original filename stem, narrowed by capture date when the file has one.
    private static func match(file: URL, video: Bool) -> PHAsset? {
        let stem = file.deletingPathExtension().lastPathComponent.lowercased()
        guard !stem.isEmpty, stem != "fullsizerender" else { return nil }
        let options = PHFetchOptions()
        options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
        let mediaType = video ? PHAssetMediaType.video : .image
        if let date = video ? nil : captureDate(of: file) {
            // EXIF dates have no reliable zone; ±14h covers any offset.
            options.predicate = NSPredicate(format: "mediaType == %d AND creationDate >= %@ AND creationDate <= %@",
                                            mediaType.rawValue,
                                            date.addingTimeInterval(-14 * 3600) as NSDate,
                                            date.addingTimeInterval(14 * 3600) as NSDate)
        } else {
            options.predicate = NSPredicate(format: "mediaType == %d", mediaType.rawValue)
            options.fetchLimit = 3000
        }
        let assets = PHAsset.fetchAssets(with: options)
        var found: [PHAsset] = []
        assets.enumerateObjects { asset, _, stop in
            let names = PHAssetResource.assetResources(for: asset).map {
                ($0.originalFilename as NSString).deletingPathExtension.lowercased()
            }
            if names.contains(stem) {
                found.append(asset)
                if found.count > 1 { stop.pointee = true }
            }
        }
        return found.count == 1 ? found[0] : nil
    }

    private static func captureDate(of file: URL) -> Date? {
        guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
              let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let exif = props[kCGImagePropertyExifDictionary] as? [CFString: Any],
              let text = exif[kCGImagePropertyExifDateTimeOriginal] as? String
        else { return nil }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy:MM:dd HH:mm:ss"
        formatter.timeZone = .current
        return formatter.date(from: text)
    }
}
