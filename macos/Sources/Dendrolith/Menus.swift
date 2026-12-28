import AppKit

/// The menu bar and the menus of the other button. What is in them the core says.
@MainActor final class Menus: NSObject, NSMenuDelegate, NSMenuItemValidation {
    static let shared = Menus()

    final class What: NSObject {
        let id: String, arg: String, window: UInt32?, run: (() -> Void)?
        init(_ id: String, _ arg: String = "", window: UInt32? = nil, run: (() -> Void)? = nil) { (self.id, self.arg, self.window, self.run) = (id, arg, window, run) }
    }

    /// Whoever has the keys does these.
    static let standard: [String: Selector] = [
        "edit.undo": Selector(("undo:")), "edit.redo": Selector(("redo:")), "edit.cut": #selector(NSText.cut(_:)), "edit.copy": #selector(NSText.copy(_:)),
        "edit.paste": #selector(NSText.paste(_:)), "edit.select-all": #selector(NSResponder.selectAll(_:)),
    ]
    private weak var recent: NSMenu?

    func item(_ title: String, _ id: String, _ arg: String = "", window: UInt32? = nil) -> NSMenuItem {
        let i = NSMenuItem(title: title, action: #selector(press(_:)), keyEquivalent: "")
        i.target = self
        i.representedObject = What(id, arg, window: window)
        return i
    }
    func item(_ title: String, _ run: @escaping () -> Void) -> NSMenuItem {
        let i = NSMenuItem(title: title, action: #selector(press(_:)), keyEquivalent: "")
        i.target = self
        i.representedObject = What("", run: run)
        return i
    }

    @objc func press(_ i: NSMenuItem) {
        guard let w = i.representedObject as? What else { return }
        if let run = w.run { return run() }
        App.shared.send(w.id, w.arg, in: w.window ?? App.shared.front?.id ?? 0)
    }

    func validateMenuItem(_ i: NSMenuItem) -> Bool {
        guard let w = i.representedObject as? What, w.run == nil, !w.id.isEmpty else { return true }
        // What a menu of the other button offers can be done.
        if !w.arg.isEmpty || i.tag == 1 { return i.tag != 2 }
        let s = App.shared.core.state(window: w.window ?? App.shared.front?.id ?? 0, id: w.id)
        i.state = s.on ? .on : .off
        if !s.title.isEmpty { i.title = s.title }
        if w.id == "shell.fullscreen" { i.title = L(App.shared.front?.window.styleMask.contains(.fullScreen) == true ? "Exit Full Screen" : "Enter Full Screen") }
        return s.enabled
    }

    // MARK: the bar

    func build() {
        let main = NSMenu(), name = "Dendrolith", app = NSMenu(title: name)
        app.addItem(item(L("About {}", name)) { App.shared.about() })
        app.addItem(.separator())
        let settings = item(L("Settings…"), "shell.settings")
        settings.keyEquivalent = ","
        app.addItem(settings)
        app.addItem(.separator())
        let services = NSMenuItem(title: L("Services"), action: nil, keyEquivalent: "")
        services.submenu = NSMenu()
        NSApp.servicesMenu = services.submenu
        app.addItem(services)
        app.addItem(.separator())
        app.addItem(withTitle: L("Hide {}", name), action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        app.addItem(withTitle: L("Hide Others"), action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h").keyEquivalentModifierMask = [.command, .option]
        app.addItem(withTitle: L("Show All"), action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
        app.addItem(.separator())
        app.addItem(withTitle: L("Quit {}", name), action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        add(app, to: main)

        var stack: [NSMenu] = [main]
        let all = App.shared.core.menus(window: 0)
        for (n, i) in all.enumerated() {
            while stack.count > Int(i.depth) + 1 { stack.removeLast() }
            let menu = stack.last!
            if i.line { menu.addItem(.separator()); continue }
            // What is known fills its menu when it opens.
            if i.id == "file.open-path" { continue }
            if i.id.isEmpty {
                let sub = NSMenu(title: i.title)
                add(sub, to: menu)
                stack.append(sub)
                if i.title == L("Open Recent") { recent = sub; sub.delegate = self }
                if i.title == L("Window"), n > 0 { NSApp.windowsMenu = sub }
                continue
            }
            let m = Menus.standard[i.id].map { NSMenuItem(title: i.title, action: $0, keyEquivalent: "") } ?? item(i.title, i.id)
            Menus.key(i.key, m)
            menu.addItem(m)
        }
        let help = NSMenu(title: L("Help"))
        help.addItem(item(L("Quick Actions…"), "palette.commands"))
        add(help, to: main)
        NSApp.helpMenu = help
        NSApp.mainMenu = main
    }

    private func add(_ sub: NSMenu, to m: NSMenu) {
        let i = NSMenuItem(title: sub.title, action: nil, keyEquivalent: "")
        i.submenu = sub
        m.addItem(i)
    }

    func menuNeedsUpdate(_ m: NSMenu) {
        guard m === recent else { return }
        m.removeAllItems()
        for k in App.shared.core.known().prefix(20) { m.addItem(item(k.name, "file.open-path", k.path)); m.items.last?.toolTip = k.path }
        if m.items.isEmpty { m.addItem(NSMenuItem(title: L("Nothing yet"), action: nil, keyEquivalent: "")) }
    }

    // MARK: of the other button

    func context(_ what: String, _ arg: String, window: UInt32) -> NSMenu? {
        let m = NSMenu()
        for i in App.shared.core.menu(window: window, what: what, arg: arg) {
            if i.line { m.addItem(.separator()); continue }
            let x = item(i.title, i.id, i.arg, window: window)
            x.tag = i.enabled ? 1 : 2
            x.state = i.on ? .on : .off
            if !i.enabled { x.action = nil }
            Menus.key(i.key, x)
            m.addItem(x)
        }
        return m.items.isEmpty ? nil : m
    }

    /// Of commands that are named here; an empty name is a line.
    func menu(_ all: [(String, String)], window: UInt32) -> NSMenu {
        let m = NSMenu(), keys = Dictionary(App.shared.core.menus(window: window).filter { !$0.id.isEmpty }.map { ($0.id, $0.key) }, uniquingKeysWith: { a, _ in a })
        for (t, id) in all {
            if id.isEmpty { m.addItem(.separator()); continue }
            let x = item(L(t), id, window: window)
            Menus.key(keys[id] ?? "", x)
            m.addItem(x)
        }
        return m
    }

    // MARK: keys

    private static let named: [String: Int] = ["up": NSUpArrowFunctionKey, "down": NSDownArrowFunctionKey, "left": NSLeftArrowFunctionKey, "right": NSRightArrowFunctionKey, "pageup": NSPageUpFunctionKey, "pagedown": NSPageDownFunctionKey, "home": NSHomeFunctionKey, "end": NSEndFunctionKey, "delete": NSDeleteFunctionKey]

    /// `shift+cmd+n` on a menu item.
    static func key(_ k: String, _ i: NSMenuItem) {
        guard !k.isEmpty else { return }
        let (mods, letter) = split(k)
        var e = letter
        if let n = named[letter] { e = String(UnicodeScalar(n)!) }
        if letter == "space" { e = " " }
        if letter == "tab" { e = "\t" }
        if letter == "return" { e = "\r" }
        if letter == "backspace" { e = "\u{8}" }
        if letter.count > 1, letter.first == "f", let n = Int(letter.dropFirst()) { e = String(UnicodeScalar(NSF1FunctionKey + n - 1)!) }
        i.keyEquivalent = e
        i.keyEquivalentModifierMask = mods
    }

    static func split(_ k: String) -> (NSEvent.ModifierFlags, String) {
        var mods: NSEvent.ModifierFlags = [], rest = k
        for (n, f) in [("ctrl+", NSEvent.ModifierFlags.control), ("alt+", .option), ("shift+", .shift), ("cmd+", .command)] where rest.contains(n) {
            mods.insert(f)
            rest = rest.replacingOccurrences(of: n, with: "")
        }
        return (mods, rest)
    }

    /// As the system writes it: ⇧⌘N.
    static func pretty(_ k: String) -> String {
        guard !k.isEmpty else { return "" }
        let (m, l) = split(k)
        let signs = ["up": "↑", "down": "↓", "left": "←", "right": "→", "space": "␣", "tab": "⇥", "return": "↩", "backspace": "⌫", "delete": "⌦", "pageup": "⇞", "pagedown": "⇟", "home": "↖", "end": "↘"]
        return (m.contains(.control) ? "⌃" : "") + (m.contains(.option) ? "⌥" : "") + (m.contains(.shift) ? "⇧" : "") + (m.contains(.command) ? "⌘" : "") + (signs[l] ?? l.uppercased())
    }

    /// The core's name for a key that was pressed.
    static func name(_ e: NSEvent) -> String? {
        let f = e.modifierFlags
        var out = ""
        if f.contains(.control) { out += "ctrl+" }
        if f.contains(.option) { out += "alt+" }
        if f.contains(.shift) { out += "shift+" }
        if f.contains(.command) { out += "cmd+" }
        let codes: [UInt16: String] = [126: "up", 125: "down", 123: "left", 124: "right", 116: "pageup", 121: "pagedown", 115: "home", 119: "end", 36: "return", 48: "tab", 49: "space", 51: "backspace", 117: "delete", 122: "f1", 120: "f2", 99: "f3", 118: "f4", 96: "f5", 97: "f6", 98: "f7", 100: "f8", 101: "f9", 109: "f10", 103: "f11", 111: "f12"]
        if let c = codes[e.keyCode] { return out + c }
        guard let c = e.characters(byApplyingModifiers: [])?.lowercased(), !c.isEmpty, c != "\u{1b}" else { return nil }
        return out + c
    }

}
