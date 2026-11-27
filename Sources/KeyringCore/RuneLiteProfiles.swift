import Foundation

/// RuneLite's configuration profiles (~/.runelite/profiles2/profiles.json), used to let each account
/// open with its own profile via RuneLite's `--profile=<name>` option.
///
/// RuneLite matches the name exactly and silently creates an empty profile if none matches, so Keyring
/// only offers names that already exist. Names with whitespace can't be passed (RuneLite splits the
/// RUNELITE_ARGS variable on spaces), so they're listed but not selectable.
public enum RuneLiteProfiles {
    public struct Profile: Equatable, Sendable, Identifiable {
        public let name: String
        public var id: String { name }
        /// False when the name can't be passed to RuneLite (contains whitespace).
        public var isUsable: Bool { RuneLiteProfiles.isUsable(name) }
    }

    public static func isUsable(_ name: String) -> Bool {
        !name.isEmpty && !name.contains(where: \.isWhitespace) && !name.hasPrefix("$")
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
