import AppKit

/// Small modal NSAlert helpers. The app has no Dock icon, so each one brings the app forward first.
@MainActor
enum Dialogs {
    private static func makeAlert(_ title: String, _ message: String, style: NSAlert.Style = .informational) -> NSAlert {
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = message
        alert.alertStyle = style
        return alert
    }

    static func info(_ title: String, _ message: String) {
        let alert = makeAlert(title, message)
        alert.addButton(withTitle: "OK")
        alert.runModal()
    }

    static func error(_ title: String, _ error: Error) {
        let alert = makeAlert(title, error.localizedDescription, style: .warning)
        alert.addButton(withTitle: "OK")
        alert.runModal()
    }

    static func warning(_ title: String, _ message: String) {
        let alert = makeAlert(title, message, style: .warning)
        alert.addButton(withTitle: "OK")
        alert.runModal()
    }

    /// Returns the index of the button pressed (0 = first).
    static func ask(_ title: String, _ message: String, buttons: [String],
                    style: NSAlert.Style = .informational) -> Int {
        let alert = makeAlert(title, message, style: style)
        for b in buttons { alert.addButton(withTitle: b) }
        let response = alert.runModal()
        return response.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
    }

    static func confirm(_ title: String, _ message: String, ok: String, cancel: String = "Cancel",
                        style: NSAlert.Style = .informational) -> Bool {
        ask(title, message, buttons: [ok, cancel], style: style) == 0
    }

    /// Returns nil if cancelled; may return an empty string.
    static func textInput(_ title: String, _ message: String, placeholder: String = "",
                          initial: String = "", ok: String = "Continue") -> String? {
        let alert = makeAlert(title, message)
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 24))
        field.placeholderString = placeholder
        field.stringValue = initial
        alert.accessoryView = field
        alert.addButton(withTitle: ok)
        alert.addButton(withTitle: "Cancel")
        alert.window.initialFirstResponder = field
        guard alert.runModal() == .alertFirstButtonReturn else { return nil }
        return field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    /// Returns the chosen index, or nil if cancelled.
    static func choose(_ title: String, _ message: String, options: [String], ok: String) -> Int? {
        guard !options.isEmpty else { return nil }
        let alert = makeAlert(title, message)
        let popup = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 260, height: 26), pullsDown: false)
        popup.addItems(withTitles: options)
        alert.accessoryView = popup
        alert.addButton(withTitle: ok)
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else { return nil }
        return popup.indexOfSelectedItem
    }
}
