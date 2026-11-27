import Foundation
import Testing
@testable import KeyringCore

// Made-up profile names; not anyone's real profiles.
@Suite("RuneLite profiles and running clients")
struct ProfilesAndRunningTests {
    @Test func parsesProfilesSkippingInternalAndDuplicates() {
        let json = """
        {"profiles":[
          {"name":"$rsprofile","id":1},{"name":"default","id":2},{"name":"Main Raids","id":3},
          {"name":"Iron","id":4},{"name":"Iron","id":5},{"id":6}
        ]}
        """
        let profiles = RuneLiteProfiles.parse(Data(json.utf8))
        #expect(profiles.map(\.name) == ["default", "Main Raids", "Iron"])
        #expect(profiles.map(\.isUsable) == [true, true, true])
        #expect(RuneLiteProfiles.parse(Data("junk".utf8)).isEmpty)
    }

    @Test func profileArgumentOnlyForUsableNames() {
        #expect(RuneLiteProfiles.clientArgument(for: "Iron") == "--profile=Iron")
        #expect(RuneLiteProfiles.clientArgument(for: "Iron#2") == "--profile=Iron#2")
        #expect(RuneLiteProfiles.clientArgument(for: "Main Raids") == "--profile=Main Raids")
        #expect(RuneLiteProfiles.clientArgument(for: "Bad\nName") == nil)
        #expect(RuneLiteProfiles.clientArgument(for: "   ") == nil)
        #expect(RuneLiteProfiles.clientArgument(for: "$rsprofile") == nil)
        #expect(RuneLiteProfiles.clientArgument(for: "") == nil)
        #expect(RuneLiteProfiles.clientArgument(for: nil) == nil)
    }

    @Test func launchEnvironmentCarriesTagButNeverRuneLiteArgs() throws {
        let creds = try JagexCredentials(values: ["JX_SESSION_ID": "s", "JX_CHARACTER_ID": "1"])
        let id = UUID().uuidString
        let base = ["PATH": "/usr/bin", "KEYRING_ACCOUNT": "inherited", "RUNELITE_ARGS": "--evil"]
        let env = GameLauncher.environment(for: creds, base: base, accountID: id)
        #expect(env["KEYRING_ACCOUNT"] == id)
        // RUNELITE_ARGS is never set: RuneLite's launcher would apply it twice.
        #expect(env["RUNELITE_ARGS"] == nil)
        let plain = GameLauncher.environment(for: creds, base: base, accountID: nil)
        #expect(plain["KEYRING_ACCOUNT"] == nil)
    }

    @Test func profileGoesOnTheCommandLineOnceWithSavedArguments() {
        #expect(GameLauncher.arguments(profile: nil, savedClientArguments: ["--debug"]) == [])
        #expect(GameLauncher.arguments(profile: "Main Raids", savedClientArguments: []) == ["--profile=Main Raids"])
        // Saved client arguments are kept (they'd otherwise be replaced), minus the capture flag and any old profile.
        #expect(GameLauncher.arguments(profile: "Iron", savedClientArguments: ["--debug", "--insecure-write-credentials", "--profile=Old"])
                == ["--debug", "--profile=Iron"])
        #expect(GameLauncher.arguments(profile: "$rsprofile", savedClientArguments: ["--debug"]) == [])
    }

    @Test func metadataWithoutProfileStillDecodes() throws {
        let json = """
        [{"id":"\(UUID().uuidString)","nickname":"Main","order":0,"dateAdded":"2026-11-27T00:00:00Z"}]
        """
        let decoder = JSONDecoder(); decoder.dateDecodingStrategy = .iso8601
        let list = try decoder.decode([AccountMetadata].self, from: Data(json.utf8))
        #expect(list.first?.profile == nil)
    }

    /// Builds a KERN_PROCARGS2-shaped buffer.
    func procArgs(exe: String, args: [String], env: [String]) -> [UInt8] {
        var b = withUnsafeBytes(of: Int32(args.count).littleEndian, Array.init)
        b += Array(exe.utf8) + [0, 0, 0, 0]
        for a in args { b += Array(a.utf8) + [0] }
        for e in env { b += Array(e.utf8) + [0] }
        b += [0, 0]
        return b
    }

    @Test func findsTagInProcessEnvironment() {
        let id = UUID().uuidString
        let buf = procArgs(exe: "/Applications/RuneLite.app/Contents/MacOS/RuneLite",
                           args: ["/Applications/RuneLite.app/Contents/MacOS/RuneLite", "-c", "KEYRING_ACCOUNT=\(UUID().uuidString)"],
                           env: ["PATH=/usr/bin", "JX_SESSION_ID=fake", "KEYRING_ACCOUNT=\(id)", "HOME=/tmp"])
        // A tag-like *argument* is ignored; only the environment counts.
        #expect(RunningClients.findTag(inProcArgs: buf) == id)
    }

    @Test func ignoresMissingOrBogusTags() {
        #expect(RunningClients.findTag(inProcArgs: procArgs(exe: "/x", args: ["/x"], env: ["PATH=/usr/bin"])) == nil)
        #expect(RunningClients.findTag(inProcArgs: procArgs(exe: "/x", args: ["/x"], env: ["KEYRING_ACCOUNT=../../etc"])) == nil)
        #expect(RunningClients.findTag(inProcArgs: [UInt8]([1, 0])) == nil)
        #expect(RunningClients.findTag(inProcArgs: [UInt8]()) == nil)
    }

    @Test func liveScanDoesNotCrashAndFindsNothingForUnknownExecutable() {
        let r = RunningClients.scan(runeLiteExecutable: URL(fileURLWithPath: "/nonexistent/RuneLite"))
        #expect(r.isEmpty)
    }
}
