import Foundation

/// Handles the plain-text `~/.runelite/credentials.properties` that RuneLite writes.
/// The goal is to keep it on disk for as short a time as possible.
public struct CredentialsFile: Sendable {
    public let url: URL

    public init(url: URL) {
        self.url = url
    }

    public var exists: Bool { FileManager.default.fileExists(atPath: url.path) }

    public var modificationDate: Date? {
        (try? FileManager.default.attributesOfItem(atPath: url.path))?[.modificationDate] as? Date
    }

    /// Restrict the file to the current user (0600) straight away.
    public func lockDown() {
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: url.path)
    }

    public enum ReadResult: Sendable {
        case absent
        /// The file exists but doesn't (yet) contain a complete session; it may still be being written.
        case incomplete
        case credentials(JagexCredentials)
    }

    /// Lock the file down and try to parse it. Never deletes.
    public func read() -> ReadResult {
        guard exists else { return .absent }
        lockDown()
        guard let data = try? Data(contentsOf: url),
              let text = String(data: data, encoding: .utf8) ?? String(data: data, encoding: .isoLatin1)
        else { return .incomplete }
        if let creds = try? JagexCredentials(propertiesText: text) {
            return .credentials(creds)
        }
        return .incomplete
    }

    /// Remove the file. Missing file is fine.
    public func delete() throws {
        do {
            try FileManager.default.removeItem(at: url)
        } catch CocoaError.fileNoSuchFile {
            return
        }
    }
}
