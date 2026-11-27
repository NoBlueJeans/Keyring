import AppKit
import RuneLiteAccountsCore
import SwiftUI

/// One run of the guided "Add account" / "Refresh account" flow.
///
/// How the session is captured:
///  1. The Jagex Launcher is opened with RUNELITE_ARGS=--insecure-write-credentials in its environment.
///     The RuneLite launcher appends RUNELITE_ARGS to the client arguments, so no settings need editing
///     as long as the Jagex Launcher passes its environment on to RuneLite.
///  2. If the RuneLite client log shows that it started *without* the flag, we ask permission to add it
///     to RuneLite's settings.json temporarily (backed up first, removed again afterwards).
///  3. As soon as ~/.runelite/credentials.properties appears it is chmod 600'd, read, deleted, and the
///     session is saved to the Keychain.
@MainActor
final class CaptureSession: ObservableObject, Identifiable {
    enum Phase: Equatable {
        case starting
        case waiting(String)
        case succeeded(String)
        case failed(String)
    }

    let id = UUID()
    let target: AccountMetadata?
    let nickname: String
    @Published var phase: Phase = .starting

    private unowned let model: AppModel
    private var window: NSWindow?
    private var pollTask: Task<Void, Never>?
    private var startedAt = Date()
    private var usedSettingsFallback = false
    private var askedAboutFallback = false
    private var flagSeenAt: Date?
    private var finished = false
    private(set) var jagexLauncher: NSRunningApplication?

    static let pollInterval: Duration = .milliseconds(250)

    init(model: AppModel, target: AccountMetadata?, nickname: String) {
        self.model = model
        self.target = target
        self.nickname = nickname
    }

    var title: String {
        if let target { return "Refresh \(target.menuTitle)" }
        return nickname.isEmpty ? "Add account" : "Add “\(nickname)”"
    }

    // MARK: Lifecycle

    func start() {
        showWindow()
        startedAt = Date()
        Task { await openJagexLauncher() }
        pollTask = Task { [weak self] in
            while !Task.isCancelled {
                guard let self, !self.finished else { return }
                self.tick()
                try? await Task.sleep(for: Self.pollInterval)
            }
        }
    }

    private func openJagexLauncher() async {
        let config = NSWorkspace.OpenConfiguration()
        config.activates = true
        config.createsNewApplicationInstance = false
        // Not a secret: just tells the RuneLite launcher to add this client argument.
        config.environment = ["RUNELITE_ARGS": RuneLiteSettings.writeCredentialsFlag]
        do {
            jagexLauncher = try await NSWorkspace.shared.openApplication(at: model.paths.jagexLauncherApp,
                                                                         configuration: config)
            let who = target.map { "“\($0.menuTitle)”" } ?? "the account you want to add"
            phase = .waiting("""
            1. In the Jagex Launcher, log in as \(who).
            2. Select Old School RuneScape, choose RuneLite as the client, and press Play.

            When RuneLite starts, this window picks up the session automatically, saves it to the Keychain and deletes the plain-text file.
            """)
        } catch {
            fail("Couldn't open the Jagex Launcher at \(model.paths.jagexLauncherApp.path): \(error.localizedDescription)")
        }
    }

    private var tickCount = 0
    private var incompleteTicks = 0

    private func tick() {
        tickCount += 1
        switch model.credFile.read() {
        case .credentials(let creds):
            // Remove the plain-text copy first; from here on the session exists only in memory and the Keychain.
            do {
                try model.credFile.delete()
            } catch {
                fail("A session was captured but the plain-text file couldn't be deleted: \(error.localizedDescription). Please delete ~/.runelite/credentials.properties yourself.")
                return
            }
            complete(with: creds)
            return
        case .incomplete:
            incompleteTicks += 1
            if incompleteTicks > 40 { // ~10 s of an unreadable file
                try? model.credFile.delete()
                fail("RuneLite wrote a credentials file, but it didn't contain a Jagex session (JX_SESSION_ID and JX_CHARACTER_ID), so it was deleted. Make sure you pressed Play from the Jagex Launcher with RuneLite selected.")
            }
            return
        case .absent:
            incompleteTicks = 0
        }

        // Every 2 s, check how the most recent RuneLite client was started.
        guard tickCount % 8 == 0, let startup = model.clientLog.latestStartup(since: startedAt) else { return }
        if startup.args.contains(RuneLiteSettings.writeCredentialsFlag) {
            if flagSeenAt == nil { flagSeenAt = startup.date }
            if let seen = flagSeenAt, Date().timeIntervalSince(seen) > 45, case .waiting = phase {
                phase = .waiting("""
                RuneLite started with --insecure-write-credentials but hasn't written a session yet.

                This happens if RuneLite was opened directly rather than with Play in the Jagex Launcher. Close that RuneLite window and press Play in the Jagex Launcher. This window is still watching.
                """)
            }
        } else if !askedAboutFallback {
            askedAboutFallback = true
            offerSettingsFallback()
        }
    }

    /// RuneLite started without our flag, so the Jagex Launcher didn't pass its environment on.
    private func offerSettingsFallback() {
        let ok = Dialogs.confirm(
            "RuneLite didn't get the capture setting",
            """
            RuneLite started without --insecure-write-credentials, so the Jagex Launcher doesn't pass its environment on to RuneLite.

            Can I add --insecure-write-credentials to RuneLite's launcher settings (\(model.paths.runeLiteLauncherSettings.path)) for this capture? The file is backed up first, and the setting is removed again as soon as the session has been captured or you cancel.
            """,
            ok: "Add it temporarily", cancel: "Cancel capture")
        guard ok else {
            cancel()
            return
        }
        do {
            let backup = try model.settings.enableWriteCredentials()
            usedSettingsFallback = true
            startedAt = Date()
            flagSeenAt = nil
            askedAboutFallback = true
            let backupNote = backup.map { "\nA backup of the old settings is at \($0.path)." } ?? ""
            phase = .waiting("""
            The setting has been added temporarily.\(backupNote)

            Close the RuneLite window that just opened, then press Play in the Jagex Launcher again. This window is still watching.
            """)
        } catch {
            fail("Couldn't change RuneLite's settings: \(error.localizedDescription)")
        }
    }

    private func complete(with creds: JagexCredentials) {
        cleanUp()
        do {
            let summary = try model.saveCaptured(creds, nickname: nickname, target: target)
            phase = .succeeded("""
            \(summary) The plain-text file has been deleted.

            Next:
            • In the Jagex Launcher, log out, then quit it. Don't press Play in it again before quitting. It was opened in capture mode, so RuneLite would write a new plain-text session (this app would catch and remove it).
            • You can keep playing in the RuneLite window that's open now. If you launch the same account from the menu, close that window first.
            """)
        } catch AppError.cancelled {
            phase = .failed("Not saved. The captured session was discarded and nothing was written to disk.")
        } catch {
            phase = .failed("The session was captured but couldn't be saved to the Keychain: \(error.localizedDescription)\nNothing was written to disk. Try again.")
        }
    }

    private func fail(_ message: String) {
        cleanUp()
        phase = .failed(message)
    }

    /// Always runs: stop polling and undo any settings change.
    private func cleanUp() {
        guard !finished else { return }
        finished = true
        pollTask?.cancel()
        if usedSettingsFallback || model.settings.hasPendingEdit {
            do {
                try model.settings.removeWriteCredentials()
            } catch {
                Dialogs.error("Couldn't remove --insecure-write-credentials from RuneLite's settings. Remove it with RuneLite --configure.", error)
            }
        }
        // If a file slipped in after we finished (e.g. Play pressed twice), deal with it now.
        if model.credFile.exists { model.credFile.lockDown() }
    }

    func cancel() {
        cleanUp()
        close()
    }

    func quitJagexLauncher() {
        model.runningJagexLaunchers.forEach { $0.terminate() }
    }

    // MARK: Window

    func bringToFront() {
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    private func showWindow() {
        let view = CaptureView(session: self)
        let hosting = NSHostingView(rootView: view)
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 480, height: 320),
                              styleMask: [.titled, .closable],
                              backing: .buffered, defer: false)
        window.title = title
        window.contentView = hosting
        window.isReleasedWhenClosed = false
        window.level = .floating
        window.center()
        NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: window,
                                               queue: .main) { [weak self] _ in
            Task { @MainActor in self?.windowClosed() }
        }
        self.window = window
        bringToFront()
    }

    func close() {
        window?.close()
    }

    private func windowClosed() {
        cleanUp()
        window = nil
        model.captureEnded()
        // Deal with any file left behind now that the capture window is gone.
        if model.credFile.exists { model.handleExistingCredentialsFile(reason: .appeared) }
    }
}

struct CaptureView: View {
    @ObservedObject var session: CaptureSession

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            switch session.phase {
            case .starting:
                HStack(spacing: 10) {
                    ProgressView().controlSize(.small)
                    Text("Opening the Jagex Launcher…")
                }
            case .waiting(let text):
                HStack(spacing: 10) {
                    ProgressView().controlSize(.small)
                    Text("Waiting for RuneLite…").font(.headline)
                }
                Text(text).fixedSize(horizontal: false, vertical: true)
            case .succeeded(let text):
                Label("Account saved", systemImage: "checkmark.circle.fill")
                    .font(.headline).foregroundStyle(.green)
                Text(text).fixedSize(horizontal: false, vertical: true)
            case .failed(let text):
                Label("Not saved", systemImage: "exclamationmark.triangle.fill")
                    .font(.headline).foregroundStyle(.orange)
                Text(text).fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            HStack {
                Spacer()
                switch session.phase {
                case .starting, .waiting:
                    Button("Cancel") { session.cancel() }.keyboardShortcut(.cancelAction)
                case .succeeded, .failed:
                    Button("Quit Jagex Launcher") { session.quitJagexLauncher() }
                    Button("Done") { session.close() }.keyboardShortcut(.defaultAction)
                }
            }
        }
        .padding(20)
        .frame(width: 480, alignment: .topLeading)
        .frame(minHeight: 300)
    }
}
