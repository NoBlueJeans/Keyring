// Keyring release signer. Runs on the maintainer's Mac only.
//
//   release-signer keygen
//       Creates the Ed25519 update-signing key in the login Keychain (refuses if one exists)
//       and prints the PUBLIC key to embed in the apps. The private key is never printed.
//
//   release-signer public
//       Prints the public key of the key in the Keychain.
//
//   release-signer sign <macos|windows> <version> <file>
//       Reads the private key (base64) from STDIN, e.g.
//         security find-generic-password -s <service> -a ed25519 -w | release-signer sign …
//       and writes <file>.sig: a short manifest (platform, version, file name, SHA-256) plus an
//       Ed25519 signature over it. Both apps verify this before installing anything.
//
//   release-signer verify <public-key-base64> <file>
//       Checks <file>.sig against <file>.
import CryptoKit
import Foundation
import Security

let service = "io.github.nobluejeans.keyring.update-signing-key"
let account = "ed25519"

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

func keychainKey() -> Curve25519.Signing.PrivateKey? {
    let q: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: service,
        kSecAttrAccount as String: account,
        kSecReturnData as String: true,
    ]
    var out: CFTypeRef?
    guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess,
          let data = out as? Data,
          let raw = Data(base64Encoded: String(decoding: data, as: UTF8.self)) else { return nil }
    return try? Curve25519.Signing.PrivateKey(rawRepresentation: raw)
}

func sha256Hex(_ url: URL) throws -> String {
    let data = try Data(contentsOf: url)
    return SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
}

/// Must match UpdateManifest in both apps exactly.
func manifest(platform: String, version: String, fileName: String, sha256: String) -> String {
    "keyring-update-v1\nplatform: \(platform)\nversion: \(version)\nfile: \(fileName)\nsha256: \(sha256)\n"
}

let args = Array(CommandLine.arguments.dropFirst())
switch args.first {
case "keygen":
    if keychainKey() != nil { fail("An update-signing key already exists in the Keychain; refusing to replace it.") }
    let key = Curve25519.Signing.PrivateKey()
    let secret = Data(key.rawRepresentation.base64EncodedString().utf8)
    let add: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: service,
        kSecAttrAccount as String: account,
        kSecAttrLabel as String: "Keyring update-signing key",
        kSecAttrDescription as String: "Ed25519 private key that signs Keyring releases",
        kSecValueData as String: secret,
        kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlocked,
    ]
    let status = SecItemAdd(add as CFDictionary, nil)
    guard status == errSecSuccess else { fail("Couldn't save the key to the Keychain (status \(status)).") }
    print(key.publicKey.rawRepresentation.base64EncodedString())

case "public":
    guard let key = keychainKey() else { fail("No update-signing key in the Keychain.") }
    print(key.publicKey.rawRepresentation.base64EncodedString())

case "sign":
    guard args.count == 4, ["macos", "windows"].contains(args[1]) else { fail("usage: sign <macos|windows> <version> <file>") }
    let input = FileHandle.standardInput.readDataToEndOfFile()
    guard let raw = Data(base64Encoded: String(decoding: input, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)),
          let key = try? Curve25519.Signing.PrivateKey(rawRepresentation: raw) else { fail("No valid private key on stdin.") }
    let file = URL(fileURLWithPath: args[3])
    let text = manifest(platform: args[1], version: args[2], fileName: file.lastPathComponent, sha256: try sha256Hex(file))
    let signature = try key.signature(for: Data(text.utf8))
    let out = text + "signature: \(signature.base64EncodedString())\n"
    try out.write(to: file.appendingPathExtension("sig"), atomically: true, encoding: .utf8)
    print(text, terminator: "")

case "verify":
    guard args.count == 3, let pub = Data(base64Encoded: args[1]),
          let publicKey = try? Curve25519.Signing.PublicKey(rawRepresentation: pub) else { fail("usage: verify <public-key-base64> <file>") }
    let file = URL(fileURLWithPath: args[2])
    let sig = try String(contentsOf: file.appendingPathExtension("sig"), encoding: .utf8)
    guard let range = sig.range(of: "signature: ") else { fail("Malformed .sig file.") }
    let text = String(sig[..<range.lowerBound])
    let sigB64 = sig[range.upperBound...].trimmingCharacters(in: .whitespacesAndNewlines)
    guard let s = Data(base64Encoded: sigB64), publicKey.isValidSignature(s, for: Data(text.utf8)) else { fail("BAD signature") }
    guard text.contains("sha256: \(try sha256Hex(file))\n"), text.contains("file: \(file.lastPathComponent)\n") else { fail("File doesn't match the signed manifest") }
    print("OK: signature valid and file matches")

default:
    fail("usage: release-signer keygen | public | sign <macos|windows> <version> <file> | verify <pubkey> <file>")
}
