import AppKit
import SwiftUI

@main
struct RuneLiteAccountsApp: App {
    @StateObject private var model = AppModel()

    var body: some Scene {
        MenuBarExtra("RuneLite Accounts", systemImage: "person.2.badge.key") {
            MenuContent(model: model)
        }
        .menuBarExtraStyle(.menu)
    }
}

struct MenuContent: View {
    @ObservedObject var model: AppModel

    var body: some View {
        let capturing = model.capture != nil

        if model.accounts.isEmpty {
            Text("No accounts yet. Use “Add account…”")
        } else {
            ForEach(model.accounts) { account in
                Button(account.menuTitle) { model.launch(account) }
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

        Divider()

        Button("Quit RuneLite Accounts") { NSApp.terminate(nil) }
            .keyboardShortcut("q")
    }
}
