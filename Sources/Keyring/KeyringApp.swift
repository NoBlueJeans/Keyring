import AppKit
import SwiftUI

@main
struct KeyringApp: App {
    @StateObject private var model = AppModel()

    var body: some Scene {
        MenuBarExtra("Keyring", systemImage: "person.2.badge.key") {
            MenuContent(model: model)
        }
        .menuBarExtraStyle(.menu)
    }
}

struct MenuContent: View {
    @ObservedObject var model: AppModel

    var body: some View {
        let capturing = model.capture != nil

        if let update = model.availableUpdate {
            Button(model.isInstallingUpdate ? "Installing Keyring \(update.version.description)…"
                                            : "Install Keyring \(update.version.description)…") { model.installUpdate() }
                .disabled(model.isInstallingUpdate)
            Button("What's new in \(update.version.description)") { model.openUpdatePage() }
            Divider()
        }

        if model.accounts.isEmpty {
            Text("No accounts yet. Use “Add account…”")
        } else {
            ForEach(model.accounts) { account in
                // ● marks accounts with a RuneLite client open (started from Keyring).
                Button(model.isRunning(account) ? "● \(account.menuTitle)" : account.menuTitle) { model.launch(account) }
                    .disabled(capturing)
            }
            Divider()
            Button(model.isLaunchingAll ? "Launching…" : "Launch all") { model.launchAll() }
                .disabled(capturing || model.isLaunchingAll)
        }

        Divider()

        if let capture = model.capture {
            Button("Show “\(capture.title)”…") { capture.bringToFront() }
        } else {
            Button("Add account…") { model.addAccount() }
            Button("Rename account…") { model.renameAccountPrompt() }
                .disabled(model.accounts.isEmpty)
            Button("Edit accounts…") { model.showEditAccounts() }
                .disabled(model.accounts.isEmpty)
            Button("Re-add / refresh account…") { model.refreshAccount() }
                .disabled(model.accounts.isEmpty)
            Button("Remove account…") { model.removeAccount() }
                .disabled(model.accounts.isEmpty)
        }

        Divider()

        Toggle("Open at login", isOn: Binding(
            get: { model.openAtLogin },
            set: { model.setOpenAtLogin($0) }
        ))
        Toggle("Check for updates automatically", isOn: Binding(
            get: { model.checkForUpdatesAutomatically },
            set: { model.setCheckForUpdatesAutomatically($0) }
        ))
        Button(model.isCheckingForUpdates ? "Checking for updates…" : "Check for updates now…") { model.checkForUpdatesNow() }
            .disabled(model.isCheckingForUpdates)

        Divider()

        Button("About Keyring (\(AppModel.currentVersion.description))") { model.showAbout() }
        Button("Quit Keyring") { NSApp.terminate(nil) }
            .keyboardShortcut("q")
    }
}
