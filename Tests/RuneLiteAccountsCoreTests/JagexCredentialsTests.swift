import Foundation
import Testing
@testable import RuneLiteAccountsCore

// All values below are made-up fixtures, not real sessions.
@Suite("credentials.properties parsing")
struct JagexCredentialsTests {
    let javaStyleFile = """
    #Written by RuneLite
    #Thu Nov 27 02:24:00 GMT 2026
    JX_CHARACTER_ID=123456789
    JX_SESSION_ID=fake-session-abc123
    JX_DISPLAY_NAME=Iron Man 99
    JX_ACCESS_TOKEN=
    JX_REFRESH_TOKEN=
    """

    @Test func parsesTypicalFile() throws {
        let c = try JagexCredentials(propertiesText: javaStyleFile)
        #expect(c.characterID == "123456789")
        #expect(c.values["JX_SESSION_ID"] == "fake-session-abc123")
        #expect(c.displayName == "Iron Man 99")
        // Empty values are dropped rather than passed on as empty env vars.
        #expect(c.values["JX_ACCESS_TOKEN"] == nil)
        #expect(c.values["JX_REFRESH_TOKEN"] == nil)
    }

    @Test func displayNameWithSpacesAndSeparatorPadding() throws {
        let text = "JX_SESSION_ID = s1\nJX_CHARACTER_ID : 42\nJX_DISPLAY_NAME =  Lord of   Gielinor\n"
        let c = try JagexCredentials(propertiesText: text)
        #expect(c.values["JX_SESSION_ID"] == "s1")
        #expect(c.characterID == "42")
        // Leading whitespace after the separator is skipped; internal spaces are kept.
        #expect(c.displayName == "Lord of   Gielinor")
    }

    @Test func escapedLeadingSpaceAndSpecialCharacters() throws {
        let text = #"""
        JX_SESSION_ID=s1
        JX_CHARACTER_ID=42
        JX_DISPLAY_NAME=\ Space\:Name\=xé
        """#
        let c = try JagexCredentials(propertiesText: text)
        #expect(c.displayName == " Space:Name=xé")
    }

    @Test func whitespaceSeparatorAndCRLF() throws {
        let text = "JX_SESSION_ID s1\r\nJX_CHARACTER_ID\t42\r\nJX_DISPLAY_NAME=Zezima\r\n"
        let c = try JagexCredentials(propertiesText: text)
        #expect(c.values["JX_SESSION_ID"] == "s1")
        #expect(c.characterID == "42")
        #expect(c.displayName == "Zezima")
    }

    @Test func continuationLines() throws {
        let text = "JX_SESSION_ID=part1\\\n    part2\nJX_CHARACTER_ID=42\n"
        let c = try JagexCredentials(propertiesText: text)
        #expect(c.values["JX_SESSION_ID"] == "part1part2")
    }

    @Test func escapedBackslashAtEndIsNotContinuation() throws {
        let text = "JX_SESSION_ID=ends\\\\\nJX_CHARACTER_ID=42\n"
        let c = try JagexCredentials(propertiesText: text)
        #expect(c.values["JX_SESSION_ID"] == "ends\\")
        #expect(c.characterID == "42")
    }

    @Test func commentsWithBangAndIndentedComments() throws {
        let text = "! a comment\n   # indented comment\nJX_SESSION_ID=s1\nJX_CHARACTER_ID=42\n"
        let c = try JagexCredentials(propertiesText: text)
        #expect(c.values.keys.sorted() == ["JX_CHARACTER_ID", "JX_SESSION_ID"])
    }

    @Test func unknownKeysAreDropped() throws {
        let text = "JX_SESSION_ID=s1\nJX_CHARACTER_ID=42\nDYLD_INSERT_LIBRARIES=/tmp/evil.dylib\nRUNELITE_ARGS=--x\n"
        let c = try JagexCredentials(propertiesText: text)
        #expect(Set(c.environment.keys) == ["JX_SESSION_ID", "JX_CHARACTER_ID"])
    }

    @Test func missingRequiredKeysThrows() {
        #expect(throws: JagexCredentials.ValidationError.missingKeys(["JX_SESSION_ID"])) {
            try JagexCredentials(propertiesText: "JX_CHARACTER_ID=42\nJX_DISPLAY_NAME=Bob\n")
        }
        #expect(throws: JagexCredentials.ValidationError.missingKeys(["JX_SESSION_ID", "JX_CHARACTER_ID"])) {
            try JagexCredentials(propertiesText: "")
        }
        // A half-written file (key present, value empty) is not accepted.
        #expect(throws: JagexCredentials.ValidationError.self) {
            try JagexCredentials(propertiesText: "JX_SESSION_ID=\nJX_CHARACTER_ID=42")
        }
    }

    @Test func encodedRoundTrip() throws {
        let c = try JagexCredentials(propertiesText: javaStyleFile)
        let back = try JagexCredentials(encoded: c.encoded())
        #expect(back == c)
    }

    @Test func descriptionNeverContainsSecretValues() throws {
        let c = try JagexCredentials(propertiesText: javaStyleFile)
        for text in [c.description, c.debugDescription, "\(c)", String(reflecting: c)] {
            #expect(!text.contains("fake-session-abc123"))
            #expect(!text.contains("123456789"))
        }
    }
}

@Suite("Launch environment")
struct LaunchEnvironmentTests {
    @Test func scrubsInheritedVariablesAndAddsAccount() throws {
        let creds = try JagexCredentials(values: [
            "JX_SESSION_ID": "s1", "JX_CHARACTER_ID": "42", "JX_DISPLAY_NAME": "Bob",
        ])
        let base = [
            "HOME": "/Users/x", "PATH": "/usr/bin",
            "JX_SESSION_ID": "inherited", "JX_REFRESH_TOKEN": "inherited",
            "RUNELITE_ARGS": "--insecure-write-credentials", "RUNELITE_VMARGS": "-Dx=y",
        ]
        let env = GameLauncher.environment(for: creds, base: base)
        #expect(env["HOME"] == "/Users/x")
        #expect(env["JX_SESSION_ID"] == "s1")
        #expect(env["JX_CHARACTER_ID"] == "42")
        #expect(env["JX_DISPLAY_NAME"] == "Bob")
        #expect(env["JX_REFRESH_TOKEN"] == nil)
        #expect(env["RUNELITE_ARGS"] == nil)
        #expect(env["RUNELITE_VMARGS"] == nil)
    }
}
