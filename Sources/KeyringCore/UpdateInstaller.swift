import CryptoKit
import Foundation
import Security

/// The signed description of one release file (the `.sig` next to it on GitHub):
///
///     keyring-update-v1
///     platform: macos
///     version: 1.4.0
///     file: Keyring-1.4.0-macOS.zip
///     sha256: <hex>
///     signature: <base64 Ed25519 signature over all lines above>
///
/// Made by scripts/release-signer.swift with a private key that never leaves the maintainer's Keychain.
public struct UpdateManifest: Equatable, Sendable {
    public let platform: String
    public let version: AppVersion
    public let fileName: String
    public let sha256: String

    public static func text(platform: String, version: String, fileName: String, sha256: String) -> String {
        "keyring-update-v1\nplatform: \(platform)\nversion: \(version)\nfile: \(fileName)\nsha256: \(sha256)\n"
    }

    /// Verifies the signature first, then parses. Anything unexpected is rejected.
    public static func verified(_ sigFile: String, publicKey: Curve25519.Signing.PublicKey) throws -> UpdateManifest {
        guard let range = sigFile.range(of: "\nsignature: ") else { throw UpdateError.malformedSignatureFile }
        let signed = String(sigFile[..<range.lowerBound]) + "\n"
        let sigText = sigFile[range.upperBound...].trimmingCharacters(in: .whitespacesAndNewlines)
        guard let signature = Data(base64Encoded: sigText),
              publicKey.isValidSignature(signature, for: Data(signed.utf8)) else { throw UpdateError.badSignature }

        var fields: [String: String] = [:]
        let lines = signed.split(separator: "\n", omittingEmptySubsequences: false).dropLast()
        guard lines.first == "keyring-update-v1" else { throw UpdateError.malformedSignatureFile }
        for line in lines.dropFirst() {
            guard let colon = line.range(of: ": ") else { throw UpdateError.malformedSignatureFile }
            fields[String(line[..<colon.lowerBound])] = String(line[colon.upperBound...])
        }
        guard let platform = fields["platform"], let versionText = fields["version"], let version = AppVersion(versionText),
              let file = fields["file"], let sha = fields["sha256"], sha.count == 64,
              // Must be exactly what the signer writes, with nothing extra.
              text(platform: platform, version: versionText, fileName: file, sha256: sha) == signed
        else { throw UpdateError.malformedSignatureFile }
        return UpdateManifest(platform: platform, version: version, fileName: file, sha256: sha)
    }
}

public enum UpdateError: Error, LocalizedError, Equatable {
    case malformedSignatureFile
    case badSignature
    case wrongRelease(String)
    case notNewer
    case download(String)
    case hashMismatch
    case invalidApp(String)
    case cannotReplace(String)

    public var errorDescription: String? {
        switch self {
        case .malformedSignatureFile: return "The update's signature file couldn't be read."
        case .badSignature: return "The update's signature is not valid. It was not installed."
        case .wrongRelease(let what): return "The signed update doesn't match this release (\(what)). It was not installed."
        case .notNewer: return "The signed update isn't newer than this version. It was not installed."
        case .download(let what): return "Couldn't download the update: \(what)"
        case .hashMismatch: return "The downloaded file doesn't match its signature. It was not installed."
        case .invalidApp(let why): return "The downloaded app failed checks (\(why)). It was not installed."
        case .cannotReplace(let why): return "Couldn't replace Keyring: \(why)"
        }
    }
}

/// Downloads, verifies and installs a newer Keyring, then relaunches it.
public enum UpdateInstaller {
    /// Public half of the release-signing key. Updates not signed by its private half are refused.
    public static let publicKeyBase64 = "W/d6vHwCwImrbjKa1iQFiDYoIbDtN1429GiN1nYrqKM="

    public static var publicKey: Curve25519.Signing.PublicKey {
        try! Curve25519.Signing.PublicKey(rawRepresentation: Data(base64Encoded: publicKeyBase64)!)
    }

    public static func assetName(for version: AppVersion) -> String { "Keyring-\(version)-macOS.zip" }

    /// Built from the validated tag; nothing from GitHub's API response is used as a URL.
    public static func assetURL(_ name: String, release: UpdateChecker.Release) -> URL {
        URL(string: "https://github.com/\(UpdateChecker.repository)/releases/download/\(release.tag)/\(name)")!
    }

    public static func sha256Hex(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    /// Checks a signed manifest against the release we expect to install.
    public static func check(_ manifest: UpdateManifest, release: UpdateChecker.Release, current: AppVersion) throws {
        guard manifest.platform == "macos" else { throw UpdateError.wrongRelease("platform \(manifest.platform)") }
        guard manifest.version == release.version else { throw UpdateError.wrongRelease("version \(manifest.version)") }
        guard manifest.fileName == assetName(for: release.version) else { throw UpdateError.wrongRelease("file \(manifest.fileName)") }
        guard manifest.version > current else { throw UpdateError.notNewer }
    }

    private static func fetch(_ url: URL, session: URLSession, limit: Int) async throws -> Data {
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 60)
        request.setValue(UpdateChecker.userAgent, forHTTPHeaderField: "User-Agent")
        let (data, response) = try await session.data(for: request)
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else { throw UpdateError.download("\(url.lastPathComponent): status \(status)") }
        guard data.count <= limit else { throw UpdateError.download("\(url.lastPathComponent) is unexpectedly large") }
        return data
    }

    /// Downloads and fully verifies the update. Returns the new Keyring.app in a temporary folder.
    public static func download(_ release: UpdateChecker.Release, current: AppVersion,
                                expectedBundleID: String) async throws -> URL {
        let session = URLSession(configuration: .ephemeral)
        defer { session.finishTasksAndInvalidate() }

        let name = assetName(for: release.version)
        let sigData = try await fetch(assetURL(name + ".sig", release: release), session: session, limit: 64 * 1024)
        let manifest = try UpdateManifest.verified(String(decoding: sigData, as: UTF8.self), publicKey: publicKey)
        try check(manifest, release: release, current: current)

        let zip = try await fetch(assetURL(name, release: release), session: session, limit: 200 * 1024 * 1024)
        guard sha256Hex(zip) == manifest.sha256 else { throw UpdateError.hashMismatch }

        let work = FileManager.default.temporaryDirectory.appendingPathComponent("keyring-update-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
        let zipURL = work.appendingPathComponent(name)
        try zip.write(to: zipURL)
        let unzip = Process()
        unzip.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        unzip.arguments = ["-x", "-k", zipURL.path, work.appendingPathComponent("x").path]
        try unzip.run()
        unzip.waitUntilExit()
        guard unzip.terminationStatus == 0 else { throw UpdateError.invalidApp("couldn't unzip") }

        let app = work.appendingPathComponent("x/Keyring.app")
        try validate(app: app, version: manifest.version, bundleID: expectedBundleID)
        return app
    }

    /// The new app must be Keyring, the signed version, and validly code-signed. If this copy is
    /// signed with a real certificate, the new one must be signed by the same certificate too.
    public static func validate(app: URL, version: AppVersion, bundleID: String) throws {
        guard let info = NSDictionary(contentsOf: app.appendingPathComponent("Contents/Info.plist")) else {
            throw UpdateError.invalidApp("no Info.plist")
        }
        guard info["CFBundleIdentifier"] as? String == bundleID else { throw UpdateError.invalidApp("different app") }
        guard let v = info["CFBundleShortVersionString"] as? String, AppVersion(v) == version else {
            throw UpdateError.invalidApp("unexpected version")
        }
        var staticCode: SecStaticCode?
        guard SecStaticCodeCreateWithPath(app as CFURL, [], &staticCode) == errSecSuccess, let staticCode else {
            throw UpdateError.invalidApp("unreadable code signature")
        }
        let requirement = ownRequirementIfCertificateSigned()
        let flags = SecCSFlags(rawValue: kSecCSCheckAllArchitectures | kSecCSStrictValidate | kSecCSCheckNestedCode)
        let status = SecStaticCodeCheckValidity(staticCode, flags, requirement)
        guard status == errSecSuccess else {
            throw UpdateError.invalidApp(requirement == nil ? "code signature invalid" : "not signed by the same certificate")
        }
    }

    /// Our own designated requirement, unless we're ad-hoc signed (local development builds).
    static func ownRequirementIfCertificateSigned() -> SecRequirement? {
        var code: SecCode?
        guard SecCodeCopySelf([], &code) == errSecSuccess, let code else { return nil }
        var staticCode: SecStaticCode?
        guard SecCodeCopyStaticCode(code, [], &staticCode) == errSecSuccess, let staticCode else { return nil }
        var info: CFDictionary?
        guard SecCodeCopySigningInformation(staticCode, SecCSFlags(rawValue: kSecCSSigningInformation), &info) == errSecSuccess,
              let dict = info as? [String: Any] else { return nil }
        let flags = (dict[kSecCodeInfoFlags as String] as? UInt32) ?? 0
        if flags & SecCodeSignatureFlags.adhoc.rawValue != 0 { return nil }
        var requirement: SecRequirement?
        guard SecCodeCopyDesignatedRequirement(staticCode, [], &requirement) == errSecSuccess else { return nil }
        return requirement
    }

    /// Swaps `newApp` into `current`'s place. The old copy is moved aside into `backupDir` first and
    /// put back if anything goes wrong.
    public static func replace(current: URL, with newApp: URL, backupDir: URL) throws {
        let fm = FileManager.default
        let parent = current.deletingLastPathComponent()
        guard fm.isWritableFile(atPath: parent.path) else {
            throw UpdateError.cannotReplace("you don't have permission to change \(parent.path)")
        }
        // Stage next to the destination first, so the final swap is a same-folder rename.
        let staged = parent.appendingPathComponent(".Keyring-update-\(UUID().uuidString).app")
        do { try fm.moveItem(at: newApp, to: staged) } catch {
            throw UpdateError.cannotReplace(error.localizedDescription)
        }
        try fm.createDirectory(at: backupDir, withIntermediateDirectories: true)
        let backup = backupDir.appendingPathComponent("Keyring-previous-\(UUID().uuidString).app")
        do {
            try fm.moveItem(at: current, to: backup)
        } catch {
            try? fm.removeItem(at: staged)
            throw UpdateError.cannotReplace(error.localizedDescription)
        }
        do {
            try fm.moveItem(at: staged, to: current)
        } catch {
            try? fm.moveItem(at: backup, to: current) // put the old version back
            try? fm.removeItem(at: staged)
            throw UpdateError.cannotReplace(error.localizedDescription)
        }
    }

    /// Starts the app at `url` once this process has exited.
    public static func relaunch(_ url: URL) throws {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/sh")
        p.arguments = ["-c", "while /bin/kill -0 \"$1\" 2>/dev/null; do /bin/sleep 0.2; done; /usr/bin/open \"$2\"",
                       "sh", String(ProcessInfo.processInfo.processIdentifier), url.path]
        try p.run()
    }
}
