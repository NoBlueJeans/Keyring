import AppKit
import KeyringCore
import SwiftUI

/// "Edit accounts…": rename, reorder, and pick a RuneLite profile per account.
@MainActor
final class EditAccountsWindow {
    private unowned let model: AppModel
    private var window: NSWindow?

    init(model: AppModel) {
        self.model = model
    }

    func show() {
        if window == nil {
            let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 620, height: 420),
                             styleMask: [.titled, .closable, .resizable],
                             backing: .buffered, defer: false)
            w.title = "Edit Accounts"
            w.isReleasedWhenClosed = false
            w.contentView = NSHostingView(rootView: EditAccountsView(model: model))
            w.contentMinSize = NSSize(width: 560, height: 260)
            w.center()
            window = w
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }
}

/// Plain ObservableObjects instead of @State: the Command Line Tools ship without the SwiftUI
/// macro plugin that @State needs in current SDKs.
@MainActor
final class ProfileList: ObservableObject {
    @Published var items: [RuneLiteProfiles.Profile] = []
}

@MainActor
final class NicknameDraft: ObservableObject {
    @Published var text = ""
}

struct EditAccountsView: View {
    @ObservedObject var model: AppModel
    @StateObject private var profileList = ProfileList()
    private var profiles: [RuneLiteProfiles.Profile] { profileList.items }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if model.accounts.isEmpty {
                Text("No accounts yet. Use “Add account…” in the menu.")
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                List {
                    ForEach(Array(model.accounts.enumerated()), id: \.element.id) { index, account in
                        AccountRow(model: model, account: account, profiles: profiles,
                                   isFirst: index == 0, isLast: index == model.accounts.count - 1)
                    }
                }
                .listStyle(.inset(alternatesRowBackgrounds: true))
            }
            Divider()
            HStack(alignment: .top) {
                Text("**Profile** opens the account with that RuneLite profile (its own plugins and settings). “RuneLite decides” uses RuneLite’s own choice, including any profile you set as default for that account in RuneLite. Profiles with spaces in their names can’t be used; rename them in RuneLite to pick them here.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 12)
                Button("Reload Profiles") { profileList.items = model.availableProfiles() }
            }
            .padding(12)
        }
        .frame(minWidth: 560, minHeight: 260)
        .onAppear { profileList.items = model.availableProfiles() }
    }
}

private struct AccountRow: View {
    @ObservedObject var model: AppModel
    let account: AccountMetadata
    let profiles: [RuneLiteProfiles.Profile]
    let isFirst: Bool
    let isLast: Bool
    @StateObject private var draft = NicknameDraft()

    var body: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                // Saved as you type; an empty name is never saved.
                TextField("Nickname", text: Binding(
                    get: { draft.text },
                    set: { draft.text = $0; commit(restoreIfEmpty: false) }
                ))
                .textFieldStyle(.roundedBorder)
                .onSubmit { commit(restoreIfEmpty: true) }
                if let display = account.displayName {
                    Text("In-game: \(display)").font(.caption).foregroundStyle(.secondary)
                }
            }
            .frame(minWidth: 180)

            Picker("Profile", selection: Binding(
                get: { account.profile ?? "" },
                set: { model.setProfile(account.id, to: $0.isEmpty ? nil : $0) }
            )) {
                Text("RuneLite decides").tag("")
                if let current = account.profile, !profiles.contains(where: { $0.name == current }) {
                    Text("\(current) (not found)").tag(current)
                }
                ForEach(profiles) { p in
                    Text(p.isUsable ? p.name : "\(p.name) (has spaces)").tag(p.name).disabled(!p.isUsable)
                }
            }
            .labelsHidden()
            .frame(width: 190)

            Button { model.move(account.id, by: -1) } label: { Image(systemName: "chevron.up") }
                .disabled(isFirst).help("Move up")
            Button { model.move(account.id, by: 1) } label: { Image(systemName: "chevron.down") }
                .disabled(isLast).help("Move down")
        }
        .padding(.vertical, 4)
        .onAppear { draft.text = account.nickname }
        .onDisappear { commit(restoreIfEmpty: true) }
    }

    private func commit(restoreIfEmpty: Bool) {
        let name = draft.text.trimmingCharacters(in: .whitespacesAndNewlines)
        if name.isEmpty {
            if restoreIfEmpty { draft.text = account.nickname }
        } else {
            model.rename(account.id, to: name)
        }
    }
}
