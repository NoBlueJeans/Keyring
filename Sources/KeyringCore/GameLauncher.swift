import Foundation

/// Starts RuneLite with a Jagex session passed as environment variables, exactly the way the
/// Jagex Launcher does. Nothing secret is written to disk or put on the command line.
public struct GameLauncher: Sendable {
    public let paths: Paths

    public init(paths: Paths) {
        self.paths = paths
    }

    public enum LaunchError: Error, LocalizedError, Equatable {
        case runeLiteNotFound(String)
        case plainCredentialsFilePresent

        public var errorDescription: String? {
            switch self {
            case .runeLiteNotFound(let path):
                return "RuneLite wasn't found at \(path)."
            case .plainCredentialsFilePresent:
                return "~/.runelite/credentials.properties exists. RuneLite might use it instead of the account you picked, so the launch was stopped. Use “Add account…” to import or remove it."
            }
        }
    }

    /// Variables that must never leak from our own environment into RuneLite.
    static let scrubbedPrefixes = ["JX_"]
    static let scrubbedKeys: Set<String> = ["RUNELITE_ARGS", "RUNELITE_VMARGS", RunningClients.tagName]

    /// Our environment with any inherited Jagex/RuneLite variables removed and the account's added.
    public static func environment(for credentials: JagexCredentials,
                                   base: [String: String],
                                   accountID: String? = nil) -> [String: String] {
        var env = base.filter { key, _ in
            !scrubbedKeys.contains(key) && !scrubbedPrefixes.contains { key.hasPrefix($0) }
        }
        env.merge(credentials.environment) { _, new in new }
        // Lets Keyring recognise this account's game process later (see RunningClients).
        if let accountID { env[RunningClients.tagName] = accountID }
        return env
    }

    /// Command-line arguments for RuneLite's launcher. Empty unless a profile is chosen.
    ///
    /// The profile is passed on the command line, not via RUNELITE_ARGS: the launcher re-launches
    /// itself and appends RUNELITE_ARGS on both passes, and a value option given twice makes RuneLite
    /// fail to start. Command-line client arguments are passed on exactly once, but they *replace*
    /// the client arguments saved in RuneLite's launcher settings, so those are included first.
    public static func arguments(profile: String?, savedClientArguments: [String]) -> [String] {
        guard let profileArg = RuneLiteProfiles.clientArgument(for: profile) else { return [] }
        let kept = savedClientArguments.filter {
            $0 != RuneLiteSettings.writeCredentialsFlag && !$0.hasPrefix("--profile")
        }
        return kept + [profileArg]
    }

    /// Launches one RuneLite instance. Returns once the process has started.
    @discardableResult
    public func launch(_ credentials: JagexCredentials,
                       accountID: String? = nil,
                       profile: String? = nil,
                       baseEnvironment: [String: String] = ProcessInfo.processInfo.environment) throws -> Process {
        let exe = paths.runeLiteExecutable
        guard FileManager.default.isExecutableFile(atPath: exe.path) else {
            throw LaunchError.runeLiteNotFound(paths.runeLiteApp.path)
        }
        if CredentialsFile(url: paths.credentialsFile).exists {
            throw LaunchError.plainCredentialsFilePresent
        }

        let process = Process()
        process.executableURL = exe
        let saved = (try? RuneLiteSettings(paths: paths).clientArguments()) ?? []
        process.arguments = Self.arguments(profile: profile, savedClientArguments: saved)
        process.currentDirectoryURL = paths.runeLiteApp.appendingPathComponent("Contents/Resources")
        process.environment = Self.environment(for: credentials, base: baseEnvironment, accountID: accountID)
        // RuneLite's own logs go to ~/.runelite/logs; drop stdio so nothing is captured by us.
        process.standardInput = FileHandle.nullDevice
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
        return process
    }
}
