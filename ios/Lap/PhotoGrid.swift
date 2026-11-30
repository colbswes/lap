import Photos
import SwiftUI

struct PhotoGrid: View {
    @Environment(PhotoLibrary.self) private var library
    @Environment(Sender.self) private var sender
    @Binding var selection: [String]

    private let columns = Array(repeating: GridItem(.flexible(), spacing: 2), count: 4)

    var body: some View {
        let _ = library.revision
        if library.assets.count == 0 {
            ContentUnavailableView("No Photos", systemImage: "photo",
                                   description: Text("Photos you take on this iPhone show up here."))
        } else {
            ScrollView {
                LazyVGrid(columns: columns, spacing: 2) {
                    ForEach(0..<library.assets.count, id: \.self) { index in
                        if let asset = library.asset(at: index) {
                            let selected = selection.contains(asset.localIdentifier)
                            Thumbnail(asset: asset, selected: selected)
                                .onTapGesture { toggle(asset) }
                                .contextMenu {
                                    Button(selected ? "Deselect" : "Select", systemImage: selected ? "circle" : "checkmark.circle") {
                                        toggle(asset)
                                    }
                                } preview: {
                                    Preview(asset: asset)
                                }
                        }
                    }
                }
            }
            .disabled(sender.isBusy)
        }
    }

    private func toggle(_ asset: PHAsset) {
        let id = asset.localIdentifier
        if let index = selection.firstIndex(of: id) {
            selection.remove(at: index)
        } else {
            selection.append(id)
        }
    }
}

private struct Thumbnail: View {
    @Environment(PhotoLibrary.self) private var library
    @Environment(\.displayScale) private var scale
    let asset: PHAsset
    let selected: Bool
    @State private var image: UIImage?

    var body: some View {
        Color(.secondarySystemBackground)
            .aspectRatio(1, contentMode: .fit)
            .overlay {
                if let image {
                    Image(uiImage: image).resizable().scaledToFill()
                }
            }
            .clipped()
            .overlay(alignment: .bottomLeading) { badge }
            .overlay(alignment: .topTrailing) {
                if selected {
                    Image(systemName: "checkmark.circle.fill")
                        .symbolRenderingMode(.palette)
                        .foregroundStyle(.white, Color.accentColor)
                        .font(.title3)
                        .padding(4)
                }
            }
            .overlay {
                if selected { Color.white.opacity(0.25) }
            }
            .contentShape(Rectangle())
            .accessibilityElement()
            .accessibilityLabel(accessibilityText)
            .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
            .task(id: asset.localIdentifier) { await load() }
    }

    @ViewBuilder
    private var badge: some View {
        Group {
            if asset.mediaType == .video {
                Text(Duration.seconds(asset.duration).formatted(.time(pattern: .minuteSecond)))
            } else if asset.mediaSubtypes.contains(.photoLive) {
                Image(systemName: "livephoto")
            }
        }
        .font(.caption2.weight(.semibold))
        .foregroundStyle(.white)
        .shadow(radius: 2)
        .padding(4)
    }

    private var accessibilityText: String {
        let kind = asset.mediaType == .video ? "Video" : asset.mediaSubtypes.contains(.photoLive) ? "Live Photo" : "Photo"
        let date = asset.creationDate?.formatted(date: .abbreviated, time: .shortened) ?? ""
        return "\(kind), \(date)"
    }

    private func load() async {
        let side = 120 * scale
        let options = PHImageRequestOptions()
        options.deliveryMode = .opportunistic
        options.isNetworkAccessAllowed = true
        options.resizeMode = .fast
        for await next in images(size: CGSize(width: side, height: side), options: options) {
            image = next
        }
    }

    private func images(size: CGSize, options: PHImageRequestOptions) -> AsyncStream<UIImage> {
        AsyncStream { continuation in
            let id = library.imageManager.requestImage(for: asset, targetSize: size, contentMode: .aspectFill,
                                                       options: options) { image, info in
                if let image { continuation.yield(image) }
                let degraded = info?[PHImageResultIsDegradedKey] as? Bool ?? false
                if !degraded || info?[PHImageErrorKey] != nil || info?[PHImageCancelledKey] != nil {
                    continuation.finish()
                }
            }
            let manager = library.imageManager
            continuation.onTermination = { _ in manager.cancelImageRequest(id) }
        }
    }
}

/// Larger image shown when long-pressing a thumbnail.
private struct Preview: View {
    let asset: PHAsset
    @State private var image: UIImage?

    var body: some View {
        let ratio = asset.pixelHeight > 0 ? CGFloat(asset.pixelWidth) / CGFloat(asset.pixelHeight) : 1
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFit()
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .aspectRatio(ratio, contentMode: .fit)
        .frame(width: 320)
        .task {
            let options = PHImageRequestOptions()
            options.deliveryMode = .highQualityFormat
            options.isNetworkAccessAllowed = true
            image = await withCheckedContinuation { continuation in
                PHImageManager.default().requestImage(for: asset, targetSize: CGSize(width: 1200, height: 1200),
                                                      contentMode: .aspectFit, options: options) { image, _ in
                    continuation.resume(returning: image)
                }
            }
        }
    }
}
