import Foundation
import Testing
@testable import RuneLiteAccountsCore

/// Uses a throwaway service name per test so it never touches the real app's items.
@Suite("Keychain wrapper", .serialized)
struct KeychainStoreTests {
    let store = KeychainStore(service: "io.github.nobluejeans.runelite-accounts.tests.\(UUID().uuidString)")

    func cleanUp() {
        for account in (try? store.allAccounts()) ?? [] {
            try? store.delete(account: account)
        }
    }

    @Test func saveReadUpdateDelete() throws {
        defer { cleanUp() }
        #expect(try store.read(account: "a") == nil)

        try store.save(Data("one".utf8), account: "a", label: "test")
        #expect(try store.read(account: "a") == Data("one".utf8))

        try store.save(Data("two".utf8), account: "a")
        #expect(try store.read(account: "a") == Data("two".utf8))
        #expect(try store.allAccounts() == ["a"])

        try store.delete(account: "a")
        #expect(try store.read(account: "a") == nil)
        #expect(try store.allAccounts() == [])
    }

    @Test func itemsAreSeparatePerAccount() throws {
        defer { cleanUp() }
        try store.save(Data("x".utf8), account: "first")
        try store.save(Data("y".utf8), account: "second")
        #expect(try store.allAccounts() == ["first", "second"])
        try store.delete(account: "first")
        #expect(try store.read(account: "second") == Data("y".utf8))
    }

    @Test func deletingMissingItemIsNotAnError() throws {
        try store.delete(account: "does-not-exist")
    }

    @Test func servicesAreIsolated() throws {
        let other = KeychainStore(service: store.service + ".other")
        defer {
            cleanUp()
            try? other.delete(account: "shared")
        }
        try store.save(Data("mine".utf8), account: "shared")
        #expect(try other.read(account: "shared") == nil)
    }

    @Test func storesCredentialsRoundTrip() throws {
        defer { cleanUp() }
        let creds = try JagexCredentials(values: [
            "JX_SESSION_ID": "fake", "JX_CHARACTER_ID": "1", "JX_DISPLAY_NAME": "With Spaces",
        ])
        try store.save(creds.encoded(), account: "acct")
        let data = try #require(try store.read(account: "acct"))
        #expect(try JagexCredentials(encoded: data) == creds)
    }
}
