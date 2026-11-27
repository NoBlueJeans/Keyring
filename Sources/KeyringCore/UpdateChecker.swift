import Foundation

/// A release version like 1.2.0 (a leading "v" is allowed; missing parts count as 0).
public struct AppVersion: Comparable, Equatable, Sendable, CustomStringConvertible {
    public let parts: [Int]

    public init?(_ text: String) {
        var s = text.trimmingCharacters(in: .whitespaces)
        if s.hasPrefix("v") || s.hasPrefix("V") { s.removeFirst() }
        let pieces = s.split(separator: ".", omittingEmptySubsequences: false)
        guard (1...3).contains(pieces.count) else { return nil }
        var parts: [Int] = []
        for p in pieces {
            guard !p.isEmpty, p.allSatisfy(\.isASCII), p.allSatisfy(\.isNumber), let n = Int(p) else { return nil }
            parts.append(n)
        }
        while parts.count < 3 { parts.append(0) }
        self.parts = parts
    }

    public static func < (a: AppVersion, b: AppVersion) -> Bool {
        a.parts.lexicographicallyPrecedes(b.parts)
    }

    public var description: String { parts.map(String.init).joined(separator: ".") }
}

/// Checks GitHub for a newer Keyring release. Only the latest version number is fetched;
/// nothing about the user or their accounts is sent.
public struct UpdateChecker: Sendable {
    public static let repository = "NoBlueJeans/Keyring"
    public static let latestReleaseAPI = URL(string: "https://api.github.com/repos/\(repository)/releases/latest")!
    public static let userAgent = "Keyring-update-check"

    public struct Release: Equatable, Sendable {
        public let version: AppVersion
        public let tag: String
        /// Built by us from the validated tag, never taken from the response.
        public var pageURL: URL {
            URL(string: "https://github.com/\(UpdateChecker.repository)/releases/tag/\(tag)")!
        }
    }

    public enum Result: Equatable, Sendable {
        case upToDate(latest: AppVersion)
        case updateAvailable(Release)
    }

    public enum CheckError: Error, LocalizedError {
        case badResponse(Int)
        case unreadable

        public var errorDescription: String? {
            switch self {
            case .badResponse(let code): return "GitHub answered with status \(code)."
            case .unreadable: return "GitHub's answer couldn't be read."
            }
        }
    }

    public let currentVersion: AppVersion

    public init(currentVersion: AppVersion) {
        self.currentVersion = currentVersion
    }

    /// Parses the GitHub "latest release" JSON. Drafts and pre-releases are ignored.
    public static func parseLatestRelease(_ data: Data) -> Release? {
        guard let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let tag = obj["tag_name"] as? String,
              (obj["draft"] as? Bool) != true,
              (obj["prerelease"] as? Bool) != true,
              let version = AppVersion(tag) else { return nil }
        return Release(version: version, tag: tag)
    }

    public func evaluate(_ data: Data) throws -> Result {
        guard let release = Self.parseLatestRelease(data) else { throw CheckError.unreadable }
        return release.version > currentVersion ? .updateAvailable(release) : .upToDate(latest: release.version)
    }

    public func check() async throws -> Result {
        var request = URLRequest(url: Self.latestReleaseAPI, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 15)
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        request.setValue(Self.userAgent, forHTTPHeaderField: "User-Agent")
        // Ephemeral: no cookies, cache or credentials are stored or sent.
        let session = URLSession(configuration: .ephemeral)
        defer { session.finishTasksAndInvalidate() }
        let (data, response) = try await session.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else { throw CheckError.badResponse(status) }
        return try evaluate(data)
    }
}
