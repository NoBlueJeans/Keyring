import CryptoKit
import Foundation
import Testing
@testable import KeyringCore

@Suite("Update installer")
struct UpdateInstallerTests {
    let key = Curve25519.Signing.PrivateKey()
    let release = UpdateChecker.Release(version: AppVersion("1.4.0")!, tag: "v1.4.0")
    let sha = String(repeating: "ab", count: 32)

    /// Produces a .sig file exactly like scripts/release-signer.swift does.
    func sigFile(platform: String = "macos", version: String = "1.4.0",
                 file: String = "Keyring-1.4.0-macOS.zip", sha256: String? = nil,
                 signWith signer: Curve25519.Signing.PrivateKey? = nil, tamper: ((String) -> String)? = nil) throws -> String {
        let text = UpdateManifest.text(platform: platform, version: version, fileName: file, sha256: sha256 ?? sha)
        let signature = try (signer ?? key).signature(for: Data(text.utf8)).base64EncodedString()
        let signed = (tamper?(text) ?? text) + "signature: \(signature)\n"
        return signed
    }

    @Test func acceptsValidManifestForTheRelease() throws {
        let m = try UpdateManifest.verified(sigFile(), publicKey: key.publicKey)
        #expect(m == UpdateManifest(platform: "macos", version: AppVersion("1.4.0")!, fileName: "Keyring-1.4.0-macOS.zip", sha256: sha))
        try UpdateInstaller.check(m, release: release, current: AppVersion("1.3.0")!)
    }

    @Test func rejectsWrongKeyAndTampering() throws {
        #expect(throws: UpdateError.badSignature) {
            try UpdateManifest.verified(sigFile(signWith: Curve25519.Signing.PrivateKey()), publicKey: key.publicKey)
        }
        // Any edit to the signed text breaks the signature.
        #expect(throws: UpdateError.badSignature) {
            try UpdateManifest.verified(sigFile(tamper: { $0.replacingOccurrences(of: "1.4.0", with: "9.9.9") }), publicKey: key.publicKey)
        }
        #expect(throws: UpdateError.malformedSignatureFile) {
            try UpdateManifest.verified("nonsense", publicKey: key.publicKey)
        }
    }

    @Test func rejectsManifestsForOtherReleasesOrPlatforms() throws {
        let current = AppVersion("1.3.0")!
        let windows = try UpdateManifest.verified(sigFile(platform: "windows"), publicKey: key.publicKey)
        #expect(throws: UpdateError.self) { try UpdateInstaller.check(windows, release: release, current: current) }
        // A genuinely signed but older release can't be replayed as "1.4.0".
        let older = try UpdateManifest.verified(sigFile(version: "1.2.0", file: "Keyring-1.2.0-macOS.zip"), publicKey: key.publicKey)
        #expect(throws: UpdateError.self) { try UpdateInstaller.check(older, release: release, current: current) }
        let renamed = try UpdateManifest.verified(sigFile(file: "Other.zip"), publicKey: key.publicKey)
        #expect(throws: UpdateError.self) { try UpdateInstaller.check(renamed, release: release, current: current) }
        // Not newer than what's installed.
        let same = try UpdateManifest.verified(sigFile(), publicKey: key.publicKey)
        #expect(throws: UpdateError.notNewer) { try UpdateInstaller.check(same, release: release, current: AppVersion("1.4.0")!) }
    }

    @Test func assetURLsAreBuiltFromTheTag() {
        let url = UpdateInstaller.assetURL(UpdateInstaller.assetName(for: release.version) + ".sig", release: release)
        #expect(url.absoluteString == "https://github.com/NoBlueJeans/Keyring/releases/download/v1.4.0/Keyring-1.4.0-macOS.zip.sig")
    }

    @Test func embeddedPublicKeyLoads() {
        #expect(UpdateInstaller.publicKey.rawRepresentation.count == 32)
    }

    @Test func validateRejectsWrongBundleOrVersion() throws {
        let sb = try Sandbox(); defer { sb.remove() }
        let app = sb.root.appendingPathComponent("Keyring.app/Contents", isDirectory: true)
        try FileManager.default.createDirectory(at: app, withIntermediateDirectories: true)
        let plist = ["CFBundleIdentifier": "io.github.nobluejeans.runelite-accounts", "CFBundleShortVersionString": "1.4.0"] as NSDictionary
        plist.write(to: app.appendingPathComponent("Info.plist"), atomically: true)
        let bundle = sb.root.appendingPathComponent("Keyring.app")
        #expect(throws: UpdateError.invalidApp("different app")) {
            try UpdateInstaller.validate(app: bundle, version: AppVersion("1.4.0")!, bundleID: "com.example.other")
        }
        #expect(throws: UpdateError.invalidApp("unexpected version")) {
            try UpdateInstaller.validate(app: bundle, version: AppVersion("1.5.0")!, bundleID: "io.github.nobluejeans.runelite-accounts")
        }
        // Right app and version, but not code-signed at all.
        #expect(throws: UpdateError.self) {
            try UpdateInstaller.validate(app: bundle, version: AppVersion("1.4.0")!, bundleID: "io.github.nobluejeans.runelite-accounts")
        }
    }

    @Test func replaceSwapsTheAppAndKeepsABackup() throws {
        let sb = try Sandbox(); defer { sb.remove() }
        let fm = FileManager.default
        let apps = sb.root.appendingPathComponent("Applications", isDirectory: true)
        let current = apps.appendingPathComponent("Keyring.app")
        let newApp = sb.root.appendingPathComponent("download/Keyring.app")
        try fm.createDirectory(at: current, withIntermediateDirectories: true)
        try fm.createDirectory(at: newApp, withIntermediateDirectories: true)
        try "old".write(to: current.appendingPathComponent("marker"), atomically: true, encoding: .utf8)
        try "new".write(to: newApp.appendingPathComponent("marker"), atomically: true, encoding: .utf8)

        let backups = sb.root.appendingPathComponent("backups")
        try UpdateInstaller.replace(current: current, with: newApp, backupDir: backups)
        #expect(try String(contentsOf: current.appendingPathComponent("marker"), encoding: .utf8) == "new")
        #expect(try fm.contentsOfDirectory(atPath: backups.path).count == 1)
        // No staging leftovers next to the app.
        #expect(try fm.contentsOfDirectory(atPath: apps.path) == ["Keyring.app"])
    }
}
