import Foundation

/// State shared between the Lap app and its share extension through the App Group.
enum Shared {
    static let appGroup = "group.com.colbymcbride.lap"
    static let defaults = UserDefaults(suiteName: appGroup) ?? .standard

    /// Copies pairing saved by builds that predate the App Group.
    static func migrateStandardDefaults() {
        guard defaults.string(forKey: "token") == nil else { return }
        let old = UserDefaults.standard
        for key in ["urls", "token", "activeURL", "deleteAfterSending"] {
            if let value = old.object(forKey: key) { defaults.set(value, forKey: key) }
        }
    }

    /// Items the share extension sent but couldn't delete; the app offers to delete them.
    static var pendingDeletes: [String] {
        get { defaults.stringArray(forKey: "pendingDeletes") ?? [] }
        set { defaults.set(Array(Set(newValue)), forKey: "pendingDeletes") }
    }
}
