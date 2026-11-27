import Darwin
import Foundation

/// Finds RuneLite clients that Keyring started, and which account each belongs to.
///
/// Keyring adds `KEYRING_ACCOUNT=<account id>` to every launch's environment. The RuneLite launcher
/// starts the game as a separate process (inheriting that environment) and exits, so the only reliable
/// link between a game window and an account is that tag. macOS lets a user read the environment of
/// their own processes (the same mechanism `ps -E` uses). Only processes running RuneLite's executable
/// are examined, only the tag is extracted, and the buffer is wiped immediately, because the rest of
/// that environment contains the account's session.
public enum RunningClients {
    public static let tagName = "KEYRING_ACCOUNT"

    /// Account id → process ids of its running RuneLite client(s), newest first.
    public static func scan(runeLiteExecutable: URL) -> [String: [pid_t]] {
        let exePath = runeLiteExecutable.resolvingSymlinksInPath().path
        var result: [String: [pid_t]] = [:]
        for pid in allPIDs().sorted(by: >) where pid > 0 && executablePath(of: pid) == exePath {
            if let account = accountTag(of: pid) {
                result[account, default: []].append(pid)
            }
        }
        return result
    }

    static func allPIDs() -> [pid_t] {
        let count = proc_listallpids(nil, 0)
        guard count > 0 else { return [] }
        var pids = [pid_t](repeating: 0, count: Int(count) + 64)
        let n = proc_listallpids(&pids, Int32(pids.count * MemoryLayout<pid_t>.size))
        return n > 0 ? Array(pids.prefix(Int(n))) : []
    }

    static func executablePath(of pid: pid_t) -> String? {
        var buffer = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
        let n = proc_pidpath(pid, &buffer, UInt32(buffer.count))
        guard n > 0 else { return nil }
        return String(cString: buffer)
    }

    static func accountTag(of pid: pid_t) -> String? {
        var mib: [Int32] = [CTL_KERN, KERN_PROCARGS2, pid]
        var size = 0
        guard sysctl(&mib, 3, nil, &size, nil, 0) == 0, size > 0 else { return nil }
        var buffer = [UInt8](repeating: 0, count: size)
        defer {
            // Wipe: this buffer holds the process's whole environment, including the session.
            _ = buffer.withUnsafeMutableBytes { memset_s($0.baseAddress, $0.count, 0, $0.count) }
        }
        guard sysctl(&mib, 3, &buffer, &size, nil, 0) == 0 else { return nil }
        return findTag(inProcArgs: buffer[..<size])
    }

    /// Parses a KERN_PROCARGS2 buffer: argc, executable path, padding, argv[argc], then environment
    /// strings. Returns the value of KEYRING_ACCOUNT if present (and a plausible id).
    static func findTag<C: Collection>(inProcArgs bytes: C) -> String? where C.Element == UInt8, C.Index == Int {
        guard bytes.count > 4 else { return nil }
        let start = bytes.startIndex
        let argc = Int(bytes[start]) | Int(bytes[start + 1]) << 8 | Int(bytes[start + 2]) << 16 | Int(bytes[start + 3]) << 24
        var i = start + 4
        let end = bytes.endIndex
        // Executable path, then NUL padding.
        while i < end && bytes[i] != 0 { i += 1 }
        while i < end && bytes[i] == 0 { i += 1 }
        // Skip argv.
        var skipped = 0
        while i < end && skipped < argc {
            while i < end && bytes[i] != 0 { i += 1 }
            i += 1
            skipped += 1
        }
        let prefix = Array("\(tagName)=".utf8)
        // Environment: NUL-terminated strings until an empty one.
        while i < end && bytes[i] != 0 {
            var j = i
            while j < end && bytes[j] != 0 { j += 1 }
            let length = j - i
            if length > prefix.count && bytes[i..<(i + prefix.count)].elementsEqual(prefix) {
                let value = String(decoding: bytes[(i + prefix.count)..<j], as: UTF8.self)
                return isPlausibleID(value) ? value : nil
            }
            i = j + 1
        }
        return nil
    }

    /// Account ids are UUIDs; anything else is ignored.
    static func isPlausibleID(_ s: String) -> Bool { UUID(uuidString: s) != nil }
}
