import Foundation

/// The Jagex session that RuneLite writes to `~/.runelite/credentials.properties`
/// when started with `--insecure-write-credentials`, and that the Jagex Launcher
/// normally passes to RuneLite as environment variables.
///
/// SECURITY: this type deliberately does not conform to `CustomStringConvertible`
/// with real values; `description` is redacted so it can never be logged by accident.
public struct JagexCredentials: Equatable, Sendable, CustomStringConvertible, CustomDebugStringConvertible {
    public static let sessionIDKey = "JX_SESSION_ID"
    public static let characterIDKey = "JX_CHARACTER_ID"
    public static let displayNameKey = "JX_DISPLAY_NAME"
    public static let accessTokenKey = "JX_ACCESS_TOKEN"
    public static let refreshTokenKey = "JX_REFRESH_TOKEN"

    /// The only keys we ever keep or pass on. Anything else in the file is dropped,
    /// so a tampered file can't inject arbitrary environment variables into RuneLite.
    public static let allowedKeys: Set<String> = [
        sessionIDKey, characterIDKey, displayNameKey, accessTokenKey, refreshTokenKey,
    ]

    public static let requiredKeys: [String] = [sessionIDKey, characterIDKey]

    public enum ValidationError: Error, Equatable, LocalizedError {
        case missingKeys([String])

        public var errorDescription: String? {
            switch self {
            case .missingKeys(let keys):
                return "The credentials file is missing: \(keys.joined(separator: ", "))."
            }
        }
    }

    /// Key → value, restricted to `allowedKeys`, with empty values removed.
    public let values: [String: String]

    public init(values: [String: String]) throws {
        var filtered: [String: String] = [:]
        for (k, v) in values where Self.allowedKeys.contains(k) && !v.isEmpty {
            filtered[k] = v
        }
        let missing = Self.requiredKeys.filter { filtered[$0] == nil }
        guard missing.isEmpty else { throw ValidationError.missingKeys(missing) }
        self.values = filtered
    }

    /// Parse the text of a `credentials.properties` file.
    public init(propertiesText: String) throws {
        try self.init(values: JavaProperties.parse(propertiesText))
    }

    public var displayName: String? { values[Self.displayNameKey] }
    public var characterID: String? { values[Self.characterIDKey] }

    /// Environment variables to hand to RuneLite (same names the Jagex Launcher uses).
    public var environment: [String: String] { values }

    // MARK: Keychain serialisation

    public func encoded() throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        return try encoder.encode(values)
    }

    public init(encoded data: Data) throws {
        let dict = try JSONDecoder().decode([String: String].self, from: data)
        try self.init(values: dict)
    }

    // MARK: Redaction

    public var description: String {
        "JagexCredentials(displayName: \(displayName ?? "nil"), keys: \(values.keys.sorted()), values: <redacted>)"
    }

    public var debugDescription: String { description }
}

/// Minimal implementation of `java.util.Properties.load(Reader)` semantics:
/// comments (`#`, `!`), `=` / `:` / whitespace separators, backslash escapes,
/// `\uXXXX` escapes and line continuations.
public enum JavaProperties {
    public static func parse(_ text: String) -> [String: String] {
        var result: [String: String] = [:]
        for line in logicalLines(text) {
            let (key, value) = splitKeyValue(line)
            if !key.isEmpty { result[key] = value }
        }
        return result
    }

    /// Joins continuation lines and drops blank lines and comments.
    /// Escapes are kept intact here and resolved later.
    static func logicalLines(_ text: String) -> [String] {
        let normalised = text.replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        let natural = normalised.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)

        var out: [String] = []
        var current: String? = nil
        for raw in natural {
            let stripped = String(raw.drop(while: { $0 == " " || $0 == "\t" || $0 == "\u{0C}" }))
            if current == nil {
                if stripped.isEmpty || stripped.hasPrefix("#") || stripped.hasPrefix("!") { continue }
            }
            var piece = stripped
            if endsWithOddBackslashes(piece) {
                piece.removeLast()
                current = (current ?? "") + piece
                continue
            }
            out.append((current ?? "") + piece)
            current = nil
        }
        if let current { out.append(current) }
        return out
    }

    static func endsWithOddBackslashes(_ s: String) -> Bool {
        var count = 0
        for ch in s.reversed() {
            if ch == "\\" { count += 1 } else { break }
        }
        return count % 2 == 1
    }

    static func splitKeyValue(_ line: String) -> (String, String) {
        let chars = Array(line)
        var i = 0
        var keyEnd = chars.count
        var hasSeparator = false
        while i < chars.count {
            let c = chars[i]
            if c == "\\" { i += 2; continue }
            if c == "=" || c == ":" { keyEnd = i; hasSeparator = true; break }
            if c == " " || c == "\t" || c == "\u{0C}" { keyEnd = i; break }
            i += 1
        }
        keyEnd = min(keyEnd, chars.count)
        var v = keyEnd
        // Skip whitespace after the key.
        while v < chars.count, chars[v] == " " || chars[v] == "\t" || chars[v] == "\u{0C}" { v += 1 }
        // If the key ended with whitespace, one '=' or ':' may still follow.
        if !hasSeparator, v < chars.count, chars[v] == "=" || chars[v] == ":" { v += 1 }
        else if hasSeparator { v = keyEnd + 1 }
        while v < chars.count, chars[v] == " " || chars[v] == "\t" || chars[v] == "\u{0C}" { v += 1 }

        let key = unescape(chars[0..<keyEnd])
        let value = v < chars.count ? unescape(chars[v...]) : ""
        return (key, value)
    }

    static func unescape(_ chars: ArraySlice<Character>) -> String {
        var out = ""
        var it = chars.makeIterator()
        while let c = it.next() {
            guard c == "\\" else { out.append(c); continue }
            guard let e = it.next() else { break }
            switch e {
            case "t": out.append("\t")
            case "n": out.append("\n")
            case "r": out.append("\r")
            case "f": out.append("\u{0C}")
            case "u":
                var hex = ""
                for _ in 0..<4 { if let h = it.next() { hex.append(h) } }
                if let code = UInt32(hex, radix: 16), let scalar = Unicode.Scalar(code) {
                    out.unicodeScalars.append(scalar)
                }
            default: out.append(e)
            }
        }
        return out
    }
}
