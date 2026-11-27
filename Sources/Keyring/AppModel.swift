import AppKit
import OSLog
import KeyringCore
import ServiceManagement
import SwiftUI

/// Never log secrets: only counts, names of keys, nicknames and states go through this logger.
let log = Logger(subsystem: "io.github.nobluejeans.runelite-accounts", category: "app")

@MainActor
final class AppModel: ObservableObject {
    static let jagexLauncherBundleID = "com.jagex.launcher"
    static let launchAllGap: Duration = .seconds(5)

    let paths = Paths()
    lazy var keychain = KeychainStore()
    lazy var store = AccountStore(fileURL: paths.accountsFile)
    lazy var settings = RuneLiteSettings(paths: paths)
    lazy var launcher = GameLauncher(paths: paths)
    lazy var credFile = CredentialsFile(url: paths.credentialsFile)
    lazy var clientLog = ClientLog(url: paths.clientLog)

    @Published private(set) var accounts: [AccountMetadata] = []
    @Published private(set) var openAtLogin = false
    @Published private(set) var isLaunchingAll = false
    @Published var capture: CaptureSession?

    /// Set when GitHub has a newer release than this copy.
    @Published private(set) var availableUpdate: UpdateChecker.Release?
    @Published private(set) var isCheckingForUpdates = false
    @Published private(set) var checkForUpdatesAutomatically: Bool

    private var guardTimer: Timer?
    private var updateTimer: Timer?
    /// Modification date of a stray credentials file we've already asked about.
    private var strayFileHandled: Date?

    private static let autoCheckKey = "checkForUpdatesAutomatically"
    private static let lastCheckKey = "lastUpdateCheck"
    private static let checkInterval: TimeInterval = 24 * 60 * 60

    init() {
        UserDefaults.standard.register(defaults: [Self.autoCheckKey: true])
        checkForUpdatesAutomatically = UserDefaults.standard.bool(forKey: Self.autoCheckKey)
        // The app used to be called "RuneLite Accounts"; bring its saved account list along.
        do {
            try paths.migrateLegacyAppSupport()
        } catch {
            Dialogs.error("Couldn't move your saved account list from the old “RuneLite Accounts” folder", error)
        }
        reload()
        refreshLoginItemState()
        recoverInterruptedCapture()
        startStrayFileGuard()
        startUpdateTimer()
        startRunningTimer()
    }

    // MARK: Update notice

    static var currentVersion: AppVersion {
        let text = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
        return AppVersion(text) ?? AppVersion("0")!
    }

    func setCheckForUpdatesAutomatically(_ on: Bool) {
        checkForUpdatesAutomatically = on
        UserDefaults.standard.set(on, forKey: Self.autoCheckKey)
        if on { checkForUpdatesIfDue() } else { availableUpdate = nil }
    }

    /// Checks shortly after launch, then whenever a day has passed since the last check.
    private func startUpdateTimer() {
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .seconds(10))
            self?.checkForUpdatesIfDue()
        }
        updateTimer = Timer.scheduledTimer(withTimeInterval: 60 * 60, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.checkForUpdatesIfDue() }
        }
    }

    private func checkForUpdatesIfDue() {
        guard checkForUpdatesAutomatically else { return }
        let last = UserDefaults.standard.double(forKey: Self.lastCheckKey)
        guard Date().timeIntervalSince1970 - last >= Self.checkInterval else { return }
        Task { await runUpdateCheck(manual: false) }
    }

    func checkForUpdatesNow() {
        Task { await runUpdateCheck(manual: true) }
    }

    private func runUpdateCheck(manual: Bool) async {
        guard !isCheckingForUpdates else { return }
        isCheckingForUpdates = true
        defer { isCheckingForUpdates = false }
        do {
            let result = try await UpdateChecker(currentVersion: Self.currentVersion).check()
            UserDefaults.standard.set(Date().timeIntervalSince1970, forKey: Self.lastCheckKey)
            switch result {
            case .updateAvailable(let release):
                availableUpdate = release
                log.info("Update available: \(release.version.description, privacy: .public)")
                if manual {
                    if Dialogs.confirm("Keyring \(release.version) is available",
                                       "You have \(Self.currentVersion).",
                                       ok: "Install…", cancel: "Later") {
                        installUpdate()
                    }
                }
            case .upToDate(let latest):
                availableUpdate = nil
                if manual {
                    Dialogs.info("Keyring is up to date",
                                 "You have version \(Self.currentVersion). The latest release is \(latest).")
                }
            }
        } catch {
            // Automatic checks fail silently (e.g. offline); manual ones say why.
            if manual { Dialogs.error("Couldn't check for updates", error) }
        }
    }

    /// The standard macOS About panel, with a link to the project and the not-affiliated note.
    func showAbout() {
        let credits = NSMutableAttributedString()
        let body: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize),
            .foregroundColor: NSColor.labelColor,
        ]
        let note: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize),
            .foregroundColor: NSColor.secondaryLabelColor,
        ]
        credits.append(NSAttributedString(string: "Launch RuneLite as any of your Jagex accounts with one click.\n\n", attributes: body))
        var link = body
        link[.link] = URL(string: "https://github.com/\(UpdateChecker.repository)")!
        credits.append(NSAttributedString(string: "github.com/\(UpdateChecker.repository)", attributes: link))
        credits.append(NSAttributedString(string: "\n\nUnofficial project, not affiliated with Jagex or RuneLite.", attributes: note))
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = .center
        credits.addAttribute(.paragraphStyle, value: paragraph, range: NSRange(location: 0, length: credits.length))

        NSApp.activate(ignoringOtherApps: true)
        NSApp.orderFrontStandardAboutPanel(options: [
            .applicationName: "Keyring",
            .applicationVersion: Self.currentVersion.description,
            // The build number duplicates the version; leave it out so the panel just says "Version x.y.z".
            .version: "",
            .credits: credits,
        ])
    }

    func openUpdatePage() {
        guard let release = availableUpdate else { return }
        NSWorkspace.shared.open(release.pageURL)
    }

    @Published private(set) var isInstallingUpdate = false

    /// Asks, then downloads, verifies (signature, hash, bundle, code signature) and installs the
    /// update, and relaunches. Nothing changes unless every check passes.
    func installUpdate() {
        guard let release = availableUpdate, !isInstallingUpdate else { return }
        if capture != nil {
            Dialogs.info("Finish adding the account first", "Keyring can't update while the add-account window is open.")
            return
        }
        let choice = Dialogs.ask(
            "Install Keyring \(release.version)?",
            "Keyring will download version \(release.version) from GitHub, check that it's signed by Keyring's release key, replace itself and restart. Your saved accounts aren't affected.",
            buttons: ["Install and Restart", "View Release Notes", "Cancel"])
        switch choice {
        case 0: break
        case 1: openUpdatePage(); return
        default: return
        }
        isInstallingUpdate = true
        Task { @MainActor in
            defer { isInstallingUpdate = false }
            do {
                let current = Bundle.main.bundleURL
                let newApp = try await UpdateInstaller.download(
                    release, current: Self.currentVersion,
                    expectedBundleID: Bundle.main.bundleIdentifier ?? "io.github.nobluejeans.runelite-accounts")
                try UpdateInstaller.replace(current: current, with: newApp,
                                            backupDir: FileManager.default.temporaryDirectory.appendingPathComponent("keyring-previous"))
                log.info("Installed update \(release.version.description, privacy: .public); relaunching")
                try UpdateInstaller.relaunch(current)
                NSApp.terminate(nil)
            } catch {
                let retry = Dialogs.ask("The update wasn't installed",
                                        "\(error.localizedDescription)\n\nKeyring hasn't changed. You can download the update from the release page instead.",
                                        buttons: ["Open Release Page", "OK"], style: .warning)
                if retry == 0 { openUpdatePage() }
            }
        }
    }

    func reload() {
        do {
            accounts = try store.load()
        } catch {
            log.error("Could not read accounts.json")
            Dialogs.error("Couldn't read the saved account list", error)
        }
    }

    private func persist(_ list: [AccountMetadata]) {
        do {
            let renumbered = list.enumerated().map { i, a in var a = a; a.order = i; return a }
            try store.save(renumbered)
            accounts = renumbered
        } catch {
            Dialogs.error("Couldn't save the account list", error)
        }
    }

    // MARK: Launching

    func launch(_ account: AccountMetadata) {
        refreshRunning()
        if isRunning(account) {
            let choice = Dialogs.ask(
                "\(account.menuTitle) is already open",
                "Opening it again logs the open client out. Bring the open one to the front instead?",
                buttons: ["Bring to Front", "Open Another", "Cancel"])
            switch choice {
            case 0: bringToFront(account); return
            case 1: break
            default: return
            }
        }
        do {
            try launchOrThrow(account)
        } catch {
            Dialogs.error("Couldn't launch \(account.nickname)", error)
        }
    }

    private func launchOrThrow(_ account: AccountMetadata) throws {
        guard let data = try keychain.read(account: account.keychainAccount) else {
            throw AppError.missingKeychainItem(account.nickname)
        }
        let creds = try JagexCredentials(encoded: data)
        try launcher.launch(creds, accountID: account.id.uuidString, profile: account.profile)
        log.info("Launched RuneLite for \(account.nickname, privacy: .public)")
    }

    // MARK: Running clients

    /// Account id (uuidString) → pids of RuneLite clients Keyring started for it.
    @Published private(set) var running: [String: [pid_t]] = [:]
    private var runningTimer: Timer?

    func isRunning(_ account: AccountMetadata) -> Bool {
        !(running[account.id.uuidString] ?? []).isEmpty
    }

    func refreshRunning() {
        let found = RunningClients.scan(runeLiteExecutable: paths.runeLiteExecutable)
        if found != running { running = found }
    }

    private func startRunningTimer() {
        refreshRunning()
        runningTimer = Timer.scheduledTimer(withTimeInterval: 3, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.refreshRunning() }
        }
    }

    func bringToFront(_ account: AccountMetadata) {
        for pid in running[account.id.uuidString] ?? [] {
            if let app = NSRunningApplication(processIdentifier: pid), app.activationPolicy == .regular,
               app.activate(options: [.activateAllWindows]) {
                return
            }
        }
        Dialogs.info("Couldn't bring \(account.menuTitle) to the front", "Its RuneLite window may still be starting.")
    }

    // MARK: Editing accounts

    lazy var editor = EditAccountsWindow(model: self)

    func showEditAccounts() { editor.show() }

    func availableProfiles() -> [RuneLiteProfiles.Profile] { RuneLiteProfiles.load(paths: paths) }

    /// Menu shortcut for renaming: pick an account, type its new nickname.
    func renameAccountPrompt() {
        guard let index = Dialogs.choose("Rename account", "Choose the account to rename.",
                                         options: accounts.map(\.menuTitle), ok: "Continue") else { return }
        let account = accounts[index]
        let hint = account.displayName.map { "In-game name: \($0)." } ?? ""
        guard let name = Dialogs.textInput("Rename “\(account.nickname)”",
                                           "The nickname is what Keyring shows in its menu. \(hint)",
                                           placeholder: "Nickname", initial: account.nickname, ok: "Rename") else { return }
        if name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            Dialogs.info("Nickname can't be empty", "The account keeps its current name, “\(account.nickname)”.")
            return
        }
        rename(account.id, to: name)
    }

    func rename(_ id: UUID, to nickname: String) {
        let name = nickname.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty, let i = accounts.firstIndex(where: { $0.id == id }), accounts[i].nickname != name else { return }
        var list = accounts
        list[i].nickname = name
        persist(list)
    }

    func move(_ id: UUID, by offset: Int) {
        guard let i = accounts.firstIndex(where: { $0.id == id }) else { return }
        let j = i + offset
        guard accounts.indices.contains(j) else { return }
        var list = accounts
        list.swapAt(i, j)
        persist(list)
    }

    func setProfile(_ id: UUID, to profile: String?) {
        guard let i = accounts.firstIndex(where: { $0.id == id }) else { return }
        let value = profile.flatMap { RuneLiteProfiles.isUsable($0) ? $0 : nil }
        guard accounts[i].profile != value else { return }
        var list = accounts
        list[i].profile = value
        persist(list)
    }

    func launchAll() {
        guard !isLaunchingAll, !accounts.isEmpty else { return }
        refreshRunning()
        // Accounts that are already open are skipped, so their clients aren't logged out.
        let list = accounts.filter { !isRunning($0) }
        guard !list.isEmpty else {
            Dialogs.info("All accounts are already open", "")
            return
        }
        isLaunchingAll = true
        Task { @MainActor in
            defer { isLaunchingAll = false }
            for (i, account) in list.enumerated() {
                if i > 0 { try? await Task.sleep(for: Self.launchAllGap) }
                do {
                    try launchOrThrow(account)
                } catch {
                    Dialogs.error("Couldn't launch \(account.nickname)", error)
                    if !Dialogs.confirm("Continue launching the others?", "", ok: "Continue", cancel: "Stop") { return }
                }
            }
        }
    }

    // MARK: Removing

    func removeAccount() {
        guard let index = Dialogs.choose("Remove account", "Choose the account to remove.",
                                         options: accounts.map(\.menuTitle), ok: "Remove…") else { return }
        let account = accounts[index]
        guard Dialogs.confirm("Remove \(account.menuTitle)?",
                              "Its saved session will be deleted from the Keychain. This can't be undone, but you can add the account again at any time.",
                              ok: "Remove", style: .warning) else { return }
        do {
            try keychain.delete(account: account.keychainAccount)
            persist(accounts.filter { $0.id != account.id })
        } catch {
            Dialogs.error("Couldn't remove \(account.nickname)", error)
        }
    }

    // MARK: Adding / refreshing

    func addAccount() {
        startCapture(target: nil)
    }

    func refreshAccount() {
        guard let index = Dialogs.choose("Re-add / refresh account",
                                         "Choose the account whose session has expired. You'll log in to it again through the Jagex Launcher.",
                                         options: accounts.map(\.menuTitle), ok: "Continue") else { return }
        startCapture(target: accounts[index])
    }

    private func startCapture(target: AccountMetadata?) {
        if let capture {
            capture.bringToFront()
            return
        }
        // 1. Nickname
        var nickname = target?.nickname ?? ""
        if target == nil {
            guard let entered = Dialogs.textInput(
                "Add account",
                "Give this account a nickname (for example “Main” or “Ironman”). Leave it blank to use the in-game display name.",
                placeholder: "Nickname (optional)") else { return }
            nickname = entered
        }

        // 2. An existing plain-text credentials file is moved into the Keychain first.
        guard handleExistingCredentialsFile(reason: .beforeCapture) else { return }

        // 3. The capture needs a fresh Jagex Launcher process, so it picks up our environment.
        guard ensureJagexLauncherNotRunning() else { return }

        let session = CaptureSession(model: self, target: target, nickname: nickname)
        capture = session
        session.start()
    }

    func captureEnded() {
        capture = nil
    }

    /// Called by the capture session once a complete session has been read from disk.
    /// Returns a human-readable summary, or throws.
    func saveCaptured(_ creds: JagexCredentials, nickname: String, target: AccountMetadata?) throws -> String {
        if var target {
            // Sanity-check that it's the same Jagex character before replacing the stored session.
            if let oldData = try keychain.read(account: target.keychainAccount),
               let old = try? JagexCredentials(encoded: oldData),
               old.characterID != creds.characterID {
                let newName = creds.displayName ?? "a different character"
                guard Dialogs.confirm(
                    "This looks like a different account",
                    "You're refreshing “\(target.menuTitle)”, but the session that was captured is for \(newName). Replace it anyway?",
                    ok: "Replace", style: .warning) else {
                    throw AppError.cancelled
                }
            }
            try keychain.save(creds.encoded(), account: target.keychainAccount,
                              label: "Keyring: \(target.nickname)")
            target.displayName = creds.displayName ?? target.displayName
            target.dateRefreshed = Date()
            persist(accounts.map { $0.id == target.id ? target : $0 })
            return "The session for \(target.menuTitle) has been refreshed and stored in the Keychain."
        }

        let name = nickname.isEmpty ? (creds.displayName ?? "Account \(accounts.count + 1)") : nickname
        if let dupe = accounts.first(where: { existing in
            guard let data = try? keychain.read(account: existing.keychainAccount),
                  let c = try? JagexCredentials(encoded: data) else { return false }
            return c.characterID == creds.characterID
        }) {
            guard Dialogs.confirm(
                "Already saved",
                "This character is already saved as “\(dupe.menuTitle)”. Replace that account's session with the new one?",
                ok: "Replace") else { throw AppError.cancelled }
            return try saveCaptured(creds, nickname: name, target: dupe)
        }

        let meta = AccountMetadata(nickname: name, displayName: creds.displayName, order: accounts.count)
        try keychain.save(creds.encoded(), account: meta.keychainAccount, label: "Keyring: \(name)")
        persist(accounts + [meta])
        return "Saved “\(meta.menuTitle)” to the Keychain."
    }

    // MARK: Plain-text file handling

    enum StrayReason { case beforeCapture, appeared }

    /// Moves an existing credentials.properties into the Keychain as a backup item and deletes it.
    /// Returns false if the user cancelled.
    @discardableResult
    func handleExistingCredentialsFile(reason: StrayReason) -> Bool {
        guard credFile.exists else { return true }
        credFile.lockDown()

        let intro = reason == .beforeCapture
            ? "~/.runelite/credentials.properties already exists. It's a plain-text Jagex session, and it has to be moved out of the way before a new one can be captured."
            : "A plain-text Jagex session file (~/.runelite/credentials.properties) has appeared. While it exists, RuneLite may log in with it, and anyone who can read your files could too."

        switch credFile.read() {
        case .credentials(let creds):
            let who = creds.displayName.map { " for \($0)" } ?? ""
            let choice = Dialogs.ask(
                "Plain-text session found\(who)",
                intro + "\n\nIt will be backed up into the Keychain (not to another file) and then deleted from disk.",
                buttons: reason == .beforeCapture ? ["Back up and remove", "Cancel"]
                                                  : ["Back up and remove", "Save as an account…", "Leave it"],
                style: .warning)
            if reason == .appeared, choice == 1 {
                let nick = Dialogs.textInput("Save as an account", "Nickname for this account (blank = display name).",
                                             placeholder: "Nickname (optional)") ?? ""
                do {
                    let summary = try saveCaptured(creds, nickname: nick, target: nil)
                    try credFile.delete()
                    Dialogs.info("Saved", summary + "\n\nThe plain-text file has been deleted.")
                } catch AppError.cancelled {
                } catch {
                    Dialogs.error("Couldn't save the account", error)
                }
                return true
            }
            guard choice == 0 else { return false }
            do {
                let backupName = "backup-\(Self.stamp())"
                try keychain.save(creds.encoded(), account: backupName,
                                  label: "Keyring: backed-up credentials.properties")
                try credFile.delete()
                Dialogs.info("Backed up and removed",
                             "The old session was saved in your login Keychain as “\(KeychainStore.defaultService) / \(backupName)” and the plain-text file was deleted.")
                return true
            } catch {
                Dialogs.error("Couldn't back up the existing credentials file", error)
                return false
            }
        case .incomplete:
            let ok = Dialogs.confirm(
                "Unreadable credentials file",
                intro + "\n\nIt doesn't contain a complete Jagex session, so it can't be backed up. Delete it?",
                ok: "Delete", style: .warning)
            if ok { try? credFile.delete() }
            return ok
        case .absent:
            return true
        }
    }

    private func startStrayFileGuard() {
        guardTimer = Timer.scheduledTimer(withTimeInterval: 3, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.checkForStrayFile() }
        }
    }

    private func checkForStrayFile() {
        guard capture == nil, credFile.exists else { return }
        credFile.lockDown()
        let mtime = credFile.modificationDate
        guard mtime != strayFileHandled else { return }
        strayFileHandled = mtime
        handleExistingCredentialsFile(reason: .appeared)
    }

    // MARK: Jagex Launcher / settings

    var runningJagexLaunchers: [NSRunningApplication] {
        NSRunningApplication.runningApplications(withBundleIdentifier: Self.jagexLauncherBundleID)
    }

    private func ensureJagexLauncherNotRunning() -> Bool {
        while !runningJagexLaunchers.isEmpty {
            let choice = Dialogs.ask(
                "Quit the Jagex Launcher first",
                "The Jagex Launcher is already open. It needs to be started fresh by this app so RuneLite writes the session for capture. Quit it (log out first if it's signed in to a different account), then click Try again.",
                buttons: ["Try again", "Quit it for me", "Cancel"])
            switch choice {
            case 0: continue
            case 1:
                runningJagexLaunchers.forEach { $0.terminate() }
                Thread.sleep(forTimeInterval: 2)
            default: return false
            }
        }
        return true
    }

    private func recoverInterruptedCapture() {
        guard settings.hasPendingEdit else { return }
        do {
            try settings.removeWriteCredentials()
            Dialogs.info("Cleaned up",
                         "A previous “Add account” didn't finish, so the temporary --insecure-write-credentials setting has now been removed from RuneLite's launcher settings.")
        } catch {
            Dialogs.error("Couldn't remove the temporary RuneLite setting", error)
        }
    }

    // MARK: Open at login

    func refreshLoginItemState() {
        openAtLogin = SMAppService.mainApp.status == .enabled
    }

    func setOpenAtLogin(_ on: Bool) {
        do {
            if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
        } catch {
            Dialogs.error("Couldn't change “Open at login”", error)
        }
        refreshLoginItemState()
        if on, SMAppService.mainApp.status == .requiresApproval {
            Dialogs.info("Approval needed",
                         "macOS needs you to allow Keyring in System Settings › General › Login Items.")
            SMAppService.openSystemSettingsLoginItems()
        }
    }

    static func stamp() -> String {
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyyMMdd-HHmmss"
        return f.string(from: Date())
    }
}

enum AppError: Error, LocalizedError {
    case missingKeychainItem(String)
    case cancelled

    var errorDescription: String? {
        switch self {
        case .missingKeychainItem(let name):
            return "No saved session for \(name) was found in the Keychain. Use “Re-add / refresh account…”."
        case .cancelled:
            return "Cancelled."
        }
    }
}
