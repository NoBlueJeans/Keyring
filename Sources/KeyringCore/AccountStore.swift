import Foundation

/// Non-secret metadata about a saved account. The session itself lives only in the Keychain,
/// under `KeychainStore` account name == `id.uuidString`.
public struct AccountMetadata: Codable, Equatable, Identifiable, Sendable {
    public var id: UUID
    public var nickname: String
    public var displayName: String?
    public var order: Int
    public var dateAdded: Date
    public var dateRefreshed: Date?
    /// RuneLite configuration profile to open this account with (nil = RuneLite decides).
    public var profile: String?

    public init(id: UUID = UUID(), nickname: String, displayName: String?, order: Int,
                dateAdded: Date = Date(), dateRefreshed: Date? = nil, profile: String? = nil) {
        self.profile = profile
        self.id = id
        self.nickname = nickname
        self.displayName = displayName
        self.order = order
        self.dateAdded = dateAdded
        self.dateRefreshed = dateRefreshed
    }

    public var keychainAccount: String { id.uuidString }

    /// "Main (Zezima)" or just "Main" when the names match or the display name is unknown.
    public var menuTitle: String {
        guard let displayName, !displayName.isEmpty,
              displayName.caseInsensitiveCompare(nickname) != .orderedSame else { return nickname }
        return "\(nickname) (\(displayName))"
    }
}

/// Reads and writes `accounts.json` in the app-support folder.
public struct AccountStore: Sendable {
    public let fileURL: URL

    public init(fileURL: URL) {
        self.fileURL = fileURL
    }

    public func load() throws -> [AccountMetadata] {
        guard FileManager.default.fileExists(atPath: fileURL.path) else { return [] }
        let data = try Data(contentsOf: fileURL)
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        return try decoder.decode([AccountMetadata].self, from: data).sorted { $0.order < $1.order }
    }

    public func save(_ accounts: [AccountMetadata]) throws {
        try FileManager.default.createDirectory(at: fileURL.deletingLastPathComponent(),
                                                withIntermediateDirectories: true,
                                                attributes: [.posixPermissions: 0o700])
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        encoder.dateEncodingStrategy = .iso8601
        try encoder.encode(accounts).write(to: fileURL, options: .atomic)
    }
}
