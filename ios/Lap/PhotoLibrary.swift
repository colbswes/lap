import Observation
import Photos
import UIKit

/// The phone's photo library, newest first, kept current with library changes.
@MainActor @Observable
final class PhotoLibrary: NSObject, PHPhotoLibraryChangeObserver {
    private(set) var status = PHPhotoLibrary.authorizationStatus(for: .readWrite)
    private(set) var assets = PHFetchResult<PHAsset>()
    /// Bumped on every refresh so views re-read `assets`.
    private(set) var revision = 0

    @ObservationIgnored let imageManager = PHCachingImageManager()

    override init() {
        super.init()
        if canRead { start() }
    }

    var canRead: Bool { status == .authorized || status == .limited }

    func requestAccess() async {
        status = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        if canRead { start() }
    }

    private var started = false
    private func start() {
        guard !started else { return }
        started = true
        PHPhotoLibrary.shared().register(self)
        refresh()
    }

    private func refresh() {
        let options = PHFetchOptions()
        options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
        options.predicate = NSPredicate(format: "mediaType == %d || mediaType == %d",
                                        PHAssetMediaType.image.rawValue, PHAssetMediaType.video.rawValue)
        assets = PHAsset.fetchAssets(with: options)
        revision += 1
    }

    nonisolated func photoLibraryDidChange(_ change: PHChange) {
        Task { @MainActor in
            if let details = change.changeDetails(for: self.assets) {
                self.assets = details.fetchResultAfterChanges
                self.revision += 1
            }
        }
    }

    func asset(at index: Int) -> PHAsset? {
        index < assets.count ? assets.object(at: index) : nil
    }

    func assets(withIDs ids: some Sequence<String>) -> [PHAsset] {
        let result = PHAsset.fetchAssets(withLocalIdentifiers: Array(ids), options: nil)
        return result.objects(at: IndexSet(integersIn: 0..<result.count))
    }

    /// Moves assets to Recently Deleted. iOS always asks the user to confirm.
    func delete(_ ids: [String]) async throws {
        let assets = PHAsset.fetchAssets(withLocalIdentifiers: ids, options: nil)
        guard assets.count > 0 else { return }
        try await PHPhotoLibrary.shared().performChanges {
            PHAssetChangeRequest.deleteAssets(assets)
        }
    }
}
