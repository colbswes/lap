import Foundation
import Observation

/// Where Lap on the Mac is listening, and the token it expects.
/// Pairing comes from the `lap://pair?url=…&url=…&token=…` link Lap's Settings → iPhone copies.
@MainActor @Observable
final class Connection {
    private(set) var urls: [URL]
    private(set) var token: String
    /// The address that answered last; tried first next time.
    private(set) var activeURL: URL?
    var status: Status = .unknown

    enum Status: Equatable {
        case unknown, checking, connected, failed(String)
    }

    var isPaired: Bool { !urls.isEmpty && !token.isEmpty }

    private let defaults = Shared.defaults

    init() {
        Shared.migrateStandardDefaults()
        urls = (defaults.stringArray(forKey: "urls") ?? []).compactMap(URL.init(string:))
        token = defaults.string(forKey: "token") ?? ""
        activeURL = defaults.string(forKey: "activeURL").flatMap(URL.init(string:))
    }

    /// Accepts text containing a pairing link (extra whitespace or surrounding text is fine).
    @discardableResult
    func pair(withText text: String) -> Bool {
        guard let start = text.range(of: "lap://pair") else { return false }
        let link = text[start.lowerBound...].prefix { !$0.isWhitespace }
        guard let url = URL(string: String(link)) else { return false }
        return pair(with: url)
    }

    /// Accepts a pairing link; returns false when it isn't one.
    @discardableResult
    func pair(with link: URL) -> Bool {
        guard link.scheme == "lap", link.host() == "pair",
              let items = URLComponents(url: link, resolvingAgainstBaseURL: false)?.queryItems,
              let token = items.first(where: { $0.name == "token" })?.value, !token.isEmpty
        else { return false }
        let urls = items.filter { $0.name == "url" }.compactMap { $0.value.flatMap(URL.init(string:)) }
        guard !urls.isEmpty else { return false }
        save(urls: urls, token: token)
        Task { await check() }
        return true
    }

    func save(urls: [URL], token: String) {
        self.urls = urls
        self.token = token.trimmingCharacters(in: .whitespacesAndNewlines)
        activeURL = nil
        defaults.set(urls.map(\.absoluteString), forKey: "urls")
        defaults.set(self.token, forKey: "token")
        defaults.removeObject(forKey: "activeURL")
        status = .unknown
    }

    private var candidates: [URL] {
        guard let activeURL else { return urls }
        return [activeURL] + urls.filter { $0 != activeURL }
    }

    /// Finds an address that answers `/ping` with this token.
    func check() async {
        guard isPaired else { status = .failed("Not paired"); return }
        status = .checking
        var lastError = "Lap didn't answer"
        for base in candidates {
            var request = URLRequest(url: base.appending(path: "ping"), timeoutInterval: 4)
            request.setValue(token, forHTTPHeaderField: "X-Lap-Token")
            do {
                let (_, response) = try await URLSession.shared.data(for: request)
                let code = (response as? HTTPURLResponse)?.statusCode ?? 0
                if code == 200 {
                    activeURL = base
                    defaults.set(base.absoluteString, forKey: "activeURL")
                    status = .connected
                    return
                }
                lastError = code == 401 ? "Wrong token. Pair again from Lap." : "Lap answered \(code)"
            } catch {
                lastError = "Can't reach Lap. Is it open, with Receive photos from iPhone on, on this Wi-Fi?"
            }
        }
        status = .failed(lastError)
    }

    /// The base URL to upload to, checking reachability if needed.
    func uploadBase() async -> URL? {
        if status != .connected { await check() }
        return status == .connected ? activeURL : nil
    }
}
