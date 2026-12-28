import AppKit

/// The program as git and ssh start it to ask for a name, a password or a yes.
/// What is answered goes to them alone, through their pipe.
enum Asking {
    static let words = ["User name", "Password", "Passphrase", "Continue", "Cancel", "Connect", "Touch the security key"]

    @MainActor static func run() -> Never {
        let env = ProcessInfo.processInfo.environment
        let said = (try? JSONSerialization.jsonObject(with: Data((env["DENDROLITH_ASKS"] ?? "").utf8))) as? [String: String] ?? [:]
        func word(_ s: String) -> String { said[s] ?? s }
        let prompt = CommandLine.arguments.dropFirst().joined(separator: " ").trimmingCharacters(in: .whitespacesAndNewlines), low = prompt.lowercased()

        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        let a = NSAlert()
        /// Before the person, or in a test without the focus and with an answer.
        func ask(_ f: NSTextField? = nil) -> NSApplication.ModalResponse {
            guard env["DENDROLITH_REPORT"] != nil else {
                app.activate()
                return a.runModal()
            }
            let t = Timer(timeInterval: 0.1, repeats: false) { _ in
                MainActor.assumeIsolated {
                    f?.stringValue = env[f is NSSecureTextField ? "DENDROLITH_PASSWORD" : "DENDROLITH_NAME"] ?? ""
                    SelfTest.shot("asking-\(f is NSSecureTextField ? "password" : f != nil ? "name" : "yes")", a.window)
                    a.buttons[0].performClick(nil)
                }
            }
            RunLoop.main.add(t, forMode: .modalPanel)
            return a.runModal()
        }
        a.icon = NSApp.applicationIconImage
        let isYes = low.contains("(yes/no") || env["SSH_ASKPASS_PROMPT"] == "confirm"
        if env["SSH_ASKPASS_PROMPT"] == "none" {
            // Ssh ends this one itself once the key was touched.
            a.messageText = word("Touch the security key")
            a.informativeText = prompt
            a.addButton(withTitle: word("Cancel"))
            _ = ask()
            exit(1)
        }
        if isYes {
            a.messageText = word("Connect")
            a.informativeText = prompt
            a.addButton(withTitle: word("Connect"))
            a.addButton(withTitle: word("Cancel")).keyEquivalent = "\u{1b}"
            guard ask() == .alertFirstButtonReturn else { exit(1) }
            print("yes")
            exit(0)
        }
        let isName = low.hasPrefix("username")
        a.messageText = word(isName ? "User name" : low.contains("passphrase") ? "Passphrase" : "Password")
        a.informativeText = where_(prompt)
        a.addButton(withTitle: word("Continue"))
        a.addButton(withTitle: word("Cancel")).keyEquivalent = "\u{1b}"
        let f = isName ? NSTextField() : NSSecureTextField()
        f.frame = NSRect(x: 0, y: 0, width: 260, height: 24)
        f.setAccessibilityLabel(a.messageText)
        a.accessoryView = f
        a.window.initialFirstResponder = f
        guard ask(f) == .alertFirstButtonReturn else { exit(1) }
        print(f.stringValue)
        exit(0)
    }

    /// The address or the key a question is about, without the words round it.
    static func where_(_ s: String) -> String {
        guard let a = s.firstIndex(of: "'"), let b = s.lastIndex(of: "'"), a < b else { return s }
        return String(s[s.index(after: a)..<b])
    }
}
