import Foundation

/// RuneLite's configuration profiles (~/.runelite/profiles2/profiles.json), used to let each account
/// open with its own profile via RuneLite's `--profile=<name>` option.
///
/// RuneLite matches the name exactly and silently creates an empty profile if none matches, so Keyring
/// only offers names that already exist. The name is passed as a single command-line argument, so
/// spaces are fine.
public enum RuneLiteProfiles {
    public struct Profile: Equatable, Sendable, Identifiable {
        public let name: String
        public var id: String { name }
        /// False for names that can't be passed to RuneLite.
        public var isUsable: Bool { RuneLiteProfiles.isUsable(name) }
    }

    public static func isUsable(_ name: String) -> Bool {
        // Internal profiles ($rsprofile) aren't selectable; control characters (e.g. newlines) are refused.
        !name.trimmingCharacters(in: .whitespaces).isEmpty && !name.hasPrefix("$")
            && !name.unicodeScalars.contains { CharacterSet.controlCharacters.contains($0) }
    }

    /// Profile names in RuneLite's order, without internal ones (e.g. `$rsprofile`).
    public static func parse(_ data: Data) -> [Profile] {
        guard let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let list = obj["profiles"] as? [[String: Any]] else { return [] }
        var seen = Set<String>()
        return list.compactMap { $0["name"] as? String }
            .filter { !$0.hasPrefix("$") && seen.insert($0).inserted }
            .map(Profile.init(name:))
    }

    public static func load(paths: Paths) -> [Profile] {
        guard let data = try? Data(contentsOf: paths.runeLiteProfiles) else { return [] }
        return parse(data)
    }

    /// The client argument for `name`, or nil if it can't be used.
    public static func clientArgument(for name: String?) -> String? {
        guard let name, isUsable(name) else { return nil }
        return "--profile=\(name)"
    }
}
