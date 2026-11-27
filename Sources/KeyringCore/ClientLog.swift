import Foundation

/// Reads the RuneLite client's log to find out how it was started. RuneLite logs
/// "RuneLite <version> (launcher version <v>) starting up, args: <client args>".
/// Only client *arguments* are on that line (never the JX_* environment), so it is safe to read.
public struct ClientLog: Sendable {
    public let url: URL

    public init(url: URL) {
        self.url = url
    }

    public struct Startup: Equatable, Sendable {
        public var date: Date
        public var args: String
    }

    static let formatter: DateFormatter = {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd HH:mm:ss zzz"
        return f
    }()

    /// Every client start-up recorded in `text`, oldest first.
    public static func startups(in text: String) -> [Startup] {
        var out: [Startup] = []
        for line in text.split(separator: "\n") where line.contains("starting up, args:") {
            // "2026-11-26 22:16:02 GMT [main] INFO ..." → first three space-separated fields.
            let fields = line.split(separator: " ", maxSplits: 3)
            guard fields.count >= 3,
                  let date = formatter.date(from: "\(fields[0]) \(fields[1]) \(fields[2])"),
                  let range = line.range(of: "starting up, args:") else { continue }
            let args = line[range.upperBound...].trimmingCharacters(in: .whitespaces)
            out.append(Startup(date: date, args: args))
        }
        return out
    }

    /// The most recent client start-up at or after `date` (log timestamps have 1s resolution).
    public func latestStartup(since date: Date) -> Startup? {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        let cutoff = date.addingTimeInterval(-1)
        return Self.startups(in: text).last { $0.date >= cutoff }
    }
}
