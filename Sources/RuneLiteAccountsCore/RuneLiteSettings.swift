import Foundation

/// Reads and (only with the user's consent) edits the RuneLite launcher's settings.json,
/// which is where `--configure` stores client arguments.
public struct RuneLiteSettings: Sendable {
    public static let writeCredentialsFlag = "--insecure-write-credentials"

    public let paths: Paths

    public init(paths: Paths) {
        self.paths = paths
    }

    private struct Marker: Codable {
        var createdFile: Bool
        var backup: String?
        var date: Date
    }

    var settingsURL: URL { paths.runeLiteLauncherSettings }

    func loadJSON() throws -> [String: Any]? {
        guard FileManager.default.fileExists(atPath: settingsURL.path) else { return nil }
        let data = try Data(contentsOf: settingsURL)
        guard let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw CocoaError(.fileReadCorruptFile, userInfo: [NSFilePathErrorKey: settingsURL.path])
        }
        return obj
    }

    func writeJSON(_ obj: [String: Any]) throws {
        let data = try JSONSerialization.data(withJSONObject: obj, options: [.prettyPrinted, .sortedKeys])
        try data.write(to: settingsURL, options: .atomic)
    }

    public func clientArguments() throws -> [String] {
        (try loadJSON()?["clientArguments"] as? [String]) ?? []
    }

    public func hasWriteCredentialsFlag() throws -> Bool {
        try clientArguments().contains(Self.writeCredentialsFlag)
    }

    /// True if we added the flag earlier and haven't removed it yet (e.g. the app was quit mid-capture).
    public var hasPendingEdit: Bool {
        FileManager.default.fileExists(atPath: paths.settingsEditMarker.path)
    }

    /// Backs up settings.json, then adds `--insecure-write-credentials`.
    /// Returns the backup location (nil if there was no settings.json to back up).
    @discardableResult
    public func enableWriteCredentials(now: Date = Date()) throws -> URL? {
        let fm = FileManager.default
        try fm.createDirectory(at: paths.backupsDir, withIntermediateDirectories: true,
                               attributes: [.posixPermissions: 0o700])

        var backupURL: URL? = nil
        let existing = try loadJSON()
        // If an edit is already pending, the original was backed up then; don't back up our own edit.
        if existing != nil, !hasPendingEdit {
            let stamp = Self.timestamp(now)
            var dest = paths.backupsDir.appendingPathComponent("RuneLite-settings.json.\(stamp).bak")
            var n = 1
            while fm.fileExists(atPath: dest.path) {
                n += 1
                dest = paths.backupsDir.appendingPathComponent("RuneLite-settings.json.\(stamp)-\(n).bak")
            }
            try fm.copyItem(at: settingsURL, to: dest)
            backupURL = dest
        }

        var obj = existing ?? [:]
        var args = (obj["clientArguments"] as? [String]) ?? []
        if !args.contains(Self.writeCredentialsFlag) {
            args.append(Self.writeCredentialsFlag)
        }
        obj["clientArguments"] = args

        // Write the marker first so a crash between the two steps still gets cleaned up.
        let marker = Marker(createdFile: existing == nil, backup: backupURL?.path, date: now)
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .iso8601
        try encoder.encode(marker).write(to: paths.settingsEditMarker, options: .atomic)
        try writeJSON(obj)
        return backupURL
    }

    /// Removes `--insecure-write-credentials` again, leaving every other setting as it is now
    /// (so changes made in `--configure` meanwhile are kept). Safe to call when nothing is pending.
    public func removeWriteCredentials() throws {
        if var obj = try loadJSON() {
            let args = (obj["clientArguments"] as? [String]) ?? []
            if args.contains(Self.writeCredentialsFlag) {
                obj["clientArguments"] = args.filter { $0 != Self.writeCredentialsFlag }
                try writeJSON(obj)
            }
        }
        try? FileManager.default.removeItem(at: paths.settingsEditMarker)
    }

    static func timestamp(_ date: Date) -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyyMMdd-HHmmss"
        return f.string(from: date)
    }
}
