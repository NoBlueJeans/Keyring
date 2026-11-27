import Foundation
import Testing
@testable import KeyringCore

/// A fake home directory and RuneLite.app under a temp folder.
struct Sandbox {
    let root: URL
    let paths: Paths

    init() throws {
        root = FileManager.default.temporaryDirectory
            .appendingPathComponent("rla-tests-\(UUID().uuidString)", isDirectory: true)
        let app = root.appendingPathComponent("RuneLite.app")
        try FileManager.default.createDirectory(at: app.appendingPathComponent("Contents/Resources"),
                                                withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: root.appendingPathComponent(".runelite/logs"),
                                                withIntermediateDirectories: true)
        paths = Paths(home: root, runeLiteApp: app,
                      jagexLauncherApp: root.appendingPathComponent("Jagex Launcher.app"),
                      appSupport: root.appendingPathComponent("Support"))
    }

    func remove() { try? FileManager.default.removeItem(at: root) }
}

@Suite("RuneLite launcher settings")
struct RuneLiteSettingsTests {
    let original = """
    {
      "clientArguments": ["--developer-mode"],
      "jvmArguments": ["-Xmx2g"],
      "debug": false,
      "launchMode": "AUTO"
    }
    """

    @Test func enableBacksUpAddsFlagAndRemoveRestores() throws {
        let sb = try Sandbox(); defer { sb.remove() }
        let s = RuneLiteSettings(paths: sb.paths)
        try original.write(to: sb.paths.runeLiteLauncherSettings, atomically: true, encoding: .utf8)

        let backup = try #require(try s.enableWriteCredentials())
        #expect(try String(contentsOf: backup, encoding: .utf8) == original)
        #expect(try s.clientArguments() == ["--developer-mode", "--insecure-write-credentials"])
        #expect(s.hasPendingEdit)

        // Calling it twice must not add the flag twice.
        try s.enableWriteCredentials()
        #expect(try s.clientArguments().filter { $0 == "--insecure-write-credentials" }.count == 1)

        try s.removeWriteCredentials()
        #expect(try s.clientArguments() == ["--developer-mode"])
        #expect(!s.hasPendingEdit)

        // Other settings survive untouched.
        let obj = try JSONSerialization.jsonObject(with: Data(contentsOf: sb.paths.runeLiteLauncherSettings)) as! [String: Any]
        #expect(obj["jvmArguments"] as? [String] == ["-Xmx2g"])
        #expect(obj["launchMode"] as? String == "AUTO")
    }

    @Test func enableWorksWithoutExistingSettings() throws {
        let sb = try Sandbox(); defer { sb.remove() }
        let s = RuneLiteSettings(paths: sb.paths)
        #expect(try s.enableWriteCredentials() == nil)
        #expect(try s.hasWriteCredentialsFlag())
        try s.removeWriteCredentials()
        #expect(try !s.hasWriteCredentialsFlag())
    }
}

@Suite("Credentials file")
struct CredentialsFileTests {
    @Test func readLocksDownPermissionsAndDeleteRemoves() throws {
        let sb = try Sandbox(); defer { sb.remove() }
        let f = CredentialsFile(url: sb.paths.credentialsFile)
        guard case .absent = f.read() else { Issue.record("expected absent"); return }

        try "JX_SESSION_ID=s\nJX_CHARACTER_ID=1\nJX_DISPLAY_NAME=A B\n"
            .write(to: f.url, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: f.url.path)

        guard case .credentials(let c) = f.read() else { Issue.record("expected credentials"); return }
        #expect(c.displayName == "A B")
        let perms = try FileManager.default.attributesOfItem(atPath: f.url.path)[.posixPermissions] as? Int
        #expect(perms == 0o600)

        try f.delete()
        #expect(!f.exists)
        try f.delete() // deleting again is fine
    }

    @Test func partialFileIsIncomplete() throws {
        let sb = try Sandbox(); defer { sb.remove() }
        let f = CredentialsFile(url: sb.paths.credentialsFile)
        try "JX_CHARACTER_ID=1\n".write(to: f.url, atomically: true, encoding: .utf8)
        guard case .incomplete = f.read() else { Issue.record("expected incomplete"); return }
    }

    @Test func launchRefusesWhilePlainFileExists() throws {
        let sb = try Sandbox(); defer { sb.remove() }
        // Make a fake executable so only the credentials-file check can fail.
        let exe = sb.paths.runeLiteExecutable
        try FileManager.default.createDirectory(at: exe.deletingLastPathComponent(), withIntermediateDirectories: true)
        try "#!/bin/sh\n".write(to: exe, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: exe.path)
        try "x=y".write(to: sb.paths.credentialsFile, atomically: true, encoding: .utf8)

        let creds = try JagexCredentials(values: ["JX_SESSION_ID": "s", "JX_CHARACTER_ID": "1"])
        #expect(throws: GameLauncher.LaunchError.plainCredentialsFilePresent) {
            try GameLauncher(paths: sb.paths).launch(creds)
        }
    }
}

@Suite("Client log and metadata")
struct ClientLogAndStoreTests {
    @Test func findsStartupLinesAndArgs() throws {
        let text = """
        2026-11-26 22:16:02 GMT [main] INFO  net.runelite.client.RuneLite - RuneLite 1.13.8 (launcher version 2.7.7) starting up, args: none
        2026-11-26 22:16:03 GMT [main] INFO  something else
        2026-11-26 23:20:24 GMT [main] INFO  net.runelite.client.RuneLite - RuneLite 1.13.8 (launcher version 2.7.7) starting up, args: --insecure-write-credentials
        """
        let startups = ClientLog.startups(in: text)
        #expect(startups.count == 2)
        #expect(startups[0].args == "none")
        #expect(startups[1].args == "--insecure-write-credentials")
        #expect(startups[1].date > startups[0].date)
    }

    @Test func accountStoreRoundTripAndOrder() throws {
        let sb = try Sandbox(); defer { sb.remove() }
        let store = AccountStore(fileURL: sb.paths.accountsFile)
        #expect(try store.load() == [])
        let a = AccountMetadata(nickname: "Main", displayName: "Zezima", order: 1,
                                dateAdded: Date(timeIntervalSince1970: 1_700_000_000))
        let b = AccountMetadata(nickname: "Iron", displayName: nil, order: 0,
                                dateAdded: Date(timeIntervalSince1970: 1_700_000_000))
        try store.save([a, b])
        #expect(try store.load() == [b, a])
    }

    @Test func migratesLegacyDataFolderOnce() throws {
        let sb = try Sandbox(); defer { sb.remove() }
        let fm = FileManager.default
        let paths = Paths(home: sb.root, appSupport: sb.root.appendingPathComponent("AS/Keyring"))
        #expect(paths.legacyAppSupport.lastPathComponent == "RuneLite Accounts")

        // Nothing to move.
        #expect(try paths.migrateLegacyAppSupport() == false)

        // Old folder only: it's moved, contents intact.
        try fm.createDirectory(at: paths.legacyAppSupport, withIntermediateDirectories: true)
        try "[]".write(to: paths.legacyAppSupport.appendingPathComponent("accounts.json"), atomically: true, encoding: .utf8)
        #expect(try paths.migrateLegacyAppSupport() == true)
        #expect(fm.fileExists(atPath: paths.accountsFile.path))
        #expect(!fm.fileExists(atPath: paths.legacyAppSupport.path))

        // Both exist: never overwrite the new folder.
        try fm.createDirectory(at: paths.legacyAppSupport, withIntermediateDirectories: true)
        try "old".write(to: paths.legacyAppSupport.appendingPathComponent("accounts.json"), atomically: true, encoding: .utf8)
        #expect(try paths.migrateLegacyAppSupport() == false)
        #expect(try String(contentsOf: paths.accountsFile, encoding: .utf8) == "[]")
    }

    @Test func menuTitles() {
        #expect(AccountMetadata(nickname: "Main", displayName: "Zezima", order: 0).menuTitle == "Main (Zezima)")
        #expect(AccountMetadata(nickname: "Zezima", displayName: "zezima", order: 0).menuTitle == "Zezima")
        #expect(AccountMetadata(nickname: "Alt", displayName: nil, order: 0).menuTitle == "Alt")
    }
}
