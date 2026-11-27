import Foundation

/// All the filesystem locations the app touches, injectable for tests.
public struct Paths: Sendable {
    public var home: URL
    public var runeLiteApp: URL
    public var jagexLauncherApp: URL
    public var appSupport: URL

    public init(home: URL = FileManager.default.homeDirectoryForCurrentUser,
                runeLiteApp: URL = URL(fileURLWithPath: "/Applications/RuneLite.app"),
                jagexLauncherApp: URL = URL(fileURLWithPath: "/Applications/Jagex Launcher.app"),
                appSupport: URL? = nil) {
        self.home = home
        self.runeLiteApp = runeLiteApp
        self.jagexLauncherApp = jagexLauncherApp
        self.appSupport = appSupport ?? home
            .appendingPathComponent("Library/Application Support/Keyring", isDirectory: true)
    }

    /// Where versions before the rename to Keyring kept their data.
    public var legacyAppSupport: URL {
        appSupport.deletingLastPathComponent().appendingPathComponent("RuneLite Accounts", isDirectory: true)
    }

    /// One-time move of the pre-rename data folder. Does nothing if there's no old folder or the new
    /// one already exists (so it never overwrites anything). Returns true if it moved the folder.
    @discardableResult
    public func migrateLegacyAppSupport() throws -> Bool {
        let fm = FileManager.default
        guard fm.fileExists(atPath: legacyAppSupport.path), !fm.fileExists(atPath: appSupport.path) else { return false }
        try fm.createDirectory(at: appSupport.deletingLastPathComponent(), withIntermediateDirectories: true)
        try fm.moveItem(at: legacyAppSupport, to: appSupport)
        return true
    }

    public var dotRuneLite: URL { home.appendingPathComponent(".runelite", isDirectory: true) }
    public var credentialsFile: URL { dotRuneLite.appendingPathComponent("credentials.properties") }
    public var runeLiteProfiles: URL { dotRuneLite.appendingPathComponent("profiles2/profiles.json") }
    public var clientLog: URL { dotRuneLite.appendingPathComponent("logs/client.log") }

    public var runeLiteExecutable: URL { runeLiteApp.appendingPathComponent("Contents/MacOS/RuneLite") }
    /// The RuneLite launcher reads settings.json from its working directory, which on macOS is
    /// the bundle's Resources folder (see LauncherSettings.launcherSettingsFile()).
    public var runeLiteLauncherSettings: URL { runeLiteApp.appendingPathComponent("Contents/Resources/settings.json") }

    public var accountsFile: URL { appSupport.appendingPathComponent("accounts.json") }
    public var backupsDir: URL { appSupport.appendingPathComponent("Backups", isDirectory: true) }
    /// Present only while we have temporarily added --insecure-write-credentials to settings.json.
    public var settingsEditMarker: URL { appSupport.appendingPathComponent("settings-edit-pending.json") }
}
