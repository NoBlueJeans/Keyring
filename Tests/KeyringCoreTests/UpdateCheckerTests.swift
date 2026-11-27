import Foundation
import Testing
@testable import KeyringCore

@Suite("Update check")
struct UpdateCheckerTests {
    @Test func parsesVersions() {
        #expect(AppVersion("1.2.0")?.parts == [1, 2, 0])
        #expect(AppVersion("v1.2")?.parts == [1, 2, 0])
        #expect(AppVersion("V2")?.parts == [2, 0, 0])
        for bad in ["", "v", "1..2", "1.2.3.4", "1.2-beta", "abc", "1.x", "１.2"] {
            #expect(AppVersion(bad) == nil, "\(bad)")
        }
    }

    @Test func comparesVersions() throws {
        let v = { (s: String) in AppVersion(s)! }
        #expect(v("1.2.0") < v("1.3.0"))
        #expect(v("1.9.0") < v("1.10.0"))
        #expect(v("1.2") == v("1.2.0"))
        #expect(!(v("2.0.0") < v("1.99.99")))
    }

    private func json(tag: String, draft: Bool = false, prerelease: Bool = false, url: String = "https://evil.example/x") -> Data {
        try! JSONSerialization.data(withJSONObject: [
            "tag_name": tag, "draft": draft, "prerelease": prerelease, "html_url": url,
        ])
    }

    @Test func reportsNewerRelease() throws {
        let checker = UpdateChecker(currentVersion: AppVersion("1.2.0")!)
        let result = try checker.evaluate(json(tag: "v1.3.0"))
        guard case .updateAvailable(let r) = result else { Issue.record("expected update"); return }
        #expect(r.version == AppVersion("1.3.0"))
        // The link is built from the tag, not taken from html_url in the response.
        #expect(r.pageURL.absoluteString == "https://github.com/NoBlueJeans/Keyring/releases/tag/v1.3.0")
    }

    @Test func sameOrOlderIsUpToDate() throws {
        let checker = UpdateChecker(currentVersion: AppVersion("1.2.0")!)
        #expect(try checker.evaluate(json(tag: "v1.2.0")) == .upToDate(latest: AppVersion("1.2.0")!))
        #expect(try checker.evaluate(json(tag: "1.1.0")) == .upToDate(latest: AppVersion("1.1.0")!))
    }

    @Test func rejectsOddTagsDraftsAndJunk() {
        let checker = UpdateChecker(currentVersion: AppVersion("1.2.0")!)
        // A tag that isn't a plain version (e.g. one trying to smuggle a path) is refused.
        #expect(throws: UpdateChecker.CheckError.self) { try checker.evaluate(json(tag: "v9.0.0/../../evil")) }
        #expect(throws: UpdateChecker.CheckError.self) { try checker.evaluate(json(tag: "v1.3.0", draft: true)) }
        #expect(throws: UpdateChecker.CheckError.self) { try checker.evaluate(json(tag: "v1.3.0", prerelease: true)) }
        #expect(throws: UpdateChecker.CheckError.self) { try checker.evaluate(Data("not json".utf8)) }
    }
}
