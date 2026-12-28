import AppKit
import Islands

/// The core calls from its threads; the answer waits for the main one.
final class Bridge: Shell, @unchecked Sendable {
    private let lock = NSLock()
    private var called = false

    func wake() {
        lock.lock()
        let first = !called
        called = true
        lock.unlock()
        guard first else { return }
        DispatchQueue.main.async {
            self.lock.withLock { self.called = false }
            MainActor.assumeIsolated { App.shared.pump() }
        }
    }
}

@MainActor final class App: NSObject, NSApplicationDelegate {
    static let shared = App()

    let env = ProcessInfo.processInfo.environment
    private(set) var core: Core! // made before anything is shown
    private(set) var windows: [UInt32: WindowController] = [:]
    private var menuStamp: UInt64 = 0
    private var waiting: [URL] = []
    private var started = false
    /// Tests draw as if their window had the keyboard, and leave it to the person.
    var pretendsKeys = false
    var tested: Bool { env["DENDROLITH_REPORT"] != nil }
    /// What is copied; tests leave the person's own alone.
    lazy var board: NSPasteboard = tested ? .withUniqueName() : .general
    /// Where the shell keeps its few own numbers.
    lazy var keeps: UserDefaults? = env["DENDROLITH_SUPPORT"] == nil ? .standard : nil
    private var depth = 0, dirty = false
    let dialogs = Dialogs()
    /// What was opened in tests instead of being opened.
    private(set) var opened: [String] = []

    var support: String {
        if let s = env["DENDROLITH_SUPPORT"] { return s }
        return FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appendingPathComponent("Dendrolith").path
    }

    var front: WindowController? {
        if let k = NSApp.keyWindow as? MainWindow, let w = windows[k.id] { return w }
        // Not asked from the system: it would have to wait for the window server.
        return windows[ahead] ?? windows.values.first
    }
    /// The window that had the keys last.
    var ahead: UInt32 = 0
    var newest: UInt32 { windows.keys.max() ?? 0 }
    func window(_ id: UInt32) -> WindowController? { windows[id] }

    // MARK: beginning and end

    func applicationWillFinishLaunching(_ n: Notification) {
        UserDefaults.standard.register(defaults: ["NSAutomaticWindowAnimationsEnabled": true, "ApplePressAndHoldEnabled": false])
        // Otherwise AppKit goes on after one, and what falls then is something else.
        if tested { UserDefaults.standard.register(defaults: ["NSApplicationCrashOnExceptions": true]) }
        core = Core(support: support, shell: Bridge())
        NSWindow.allowsAutomaticWindowTabbing = false
    }

    func applicationDidFinishLaunching(_ n: Notification) {
        started = true
        let args = CommandLine.arguments.dropFirst().filter { !$0.hasPrefix("-") && FileManager.default.fileExists(atPath: $0) }
        let paths = waiting.filter(\.isFileURL).map(\.path) + args
        waiting = []
        let languages = env["DENDROLITH_LANGUAGE"].map { [$0] } ?? Locale.preferredLanguages
        let acts = core.start(open: paths, languages: languages)
        Look.now.start(core, language: core.words().isEmpty ? "en" : "ru")
        if tested { pretendsKeys = true } else { Surroundings.read() }
        Menus.shared.build()
        menuStamp = core.settingsStamp()
        run(acts)
        NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { e in
            nonisolated(unsafe) let e = e
            return MainActor.assumeIsolated { (e.window as? MainWindow).flatMap { self.windows[$0.id] }?.clicked(e) == true } ? nil : e
        }
        if tested { SelfTest.begin() } else { NSApp.activate() }
    }

    func applicationWillTerminate(_ n: Notification) { core.close() }
    func applicationSupportsSecureRestorableState(_ a: NSApplication) -> Bool { true }
    func applicationShouldTerminateAfterLastWindowClosed(_ a: NSApplication) -> Bool { false }
    func applicationShouldHandleReopen(_ a: NSApplication, hasVisibleWindows seen: Bool) -> Bool {
        if windows.isEmpty { send("file.new-window", in: 0) }
        return true
    }
    func application(_ a: NSApplication, open urls: [URL]) {
        guard started else { waiting += urls; return }
        for u in urls where u.isFileURL { run(core.open(window: front?.id ?? 0, path: u.path)) }
    }
    func applicationDockMenu(_ s: NSApplication) -> NSMenu? {
        let m = NSMenu()
        m.addItem(Menus.shared.item(L("New Window"), "file.new-window"))
        for k in core.known().prefix(8) { m.addItem(Menus.shared.item(k.name, "file.open-path", k.path)) }
        return m
    }

    // MARK: to and from the core

    func send(_ id: String, _ arg: String = "", in window: UInt32) { run(core.command(window: window, id: id, arg: arg)) }
    func pump() { run(core.pump()) }

    /// Does what the core asks for. What it asks for meanwhile is drawn once.
    func run(_ acts: [Act]) {
        depth += 1
        for a in acts { if let op = a.op { perform(op, a.id) } else { dirty = true } }
        depth -= 1
        guard depth == 0, dirty else { return }
        dirty = false
        Look.now.read(core)
        if core.settingsStamp() != menuStamp {
            menuStamp = core.settingsStamp()
            Menus.shared.build()
        }
        for (id, w) in windows { if let s = core.window(id: id) { w.update(s) } }
        dialogs.model.read()
    }

    private func answer(_ id: UInt64?, _ a: Answer) { if let id { run(core.answer(id: id, answer: a)) } }

    private func perform(_ op: ShellOp, _ id: UInt64?) {
        switch op {
        case .newWindow(let w, let frame):
            guard windows[w] == nil, let s = core.window(id: w) else { return }
            let c = WindowController(s, frame: frame)
            windows[w] = c
            ahead = w
            if tested { c.window.orderBack(nil) } else { c.window.makeKeyAndOrderFront(nil) }
        case .focusWindow(let w):
            ahead = w
            if !tested { windows[w]?.window.makeKeyAndOrderFront(nil) }
        case .closeWindow(let w):
            windows[w]?.close()
            windows[w] = nil
            send("window.closed", in: w)
        case .toast(let w, let text): if let c = windows[w] ?? front { c.say(text) }
        case .copy(let text): copy(text)
        case .reveal(let p): out("reveal \(p)") { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: p)]) }
        case .openUrl(let u):
            guard let x = URL(string: u), ["http", "https"].contains(x.scheme ?? "") else { return }
            out("url \(u)") { NSWorkspace.shared.open(x) }
        case .openWith(let p, let app): out("open \(p) \(app)") { self.open(p, with: app) }
        case .trash(let all): trash(all)
        case .ask(let w, let title, let text, let buttons, let danger): dialogs.ask(windows[w]?.window, title, text, buttons, danger) { self.answer(id, .button($0)) }
        case .form(let w, let title, let slots, let button): dialogs.form(windows[w]?.window, title, slots, button) { self.answer(id, $0.map { .words($0) } ?? .none) }
        case .openPanel(let w, let title, let files): dialogs.open(windows[w]?.window, title, files) { self.answer(id, $0.map { .words([$0]) } ?? .none) }
        case .savePanel(let w, let name): dialogs.save(windows[w]?.window, name) { self.answer(id, $0.map { .words([$0]) } ?? .none) }
        case .perform(let w, let what, let arg): extra(windows[w] ?? front, what, arg)
        case .quit: DispatchQueue.main.async { MainActor.assumeIsolated { NSApp.terminate(nil) } }
        }
    }

    /// Something that leaves the program; tests only write it down.
    private func out(_ what: String, _ body: () -> Void) { if tested { opened.append(what) } else { body() } }

    private func trash(_ all: [String]) {
        if tested {
            // Tests have a trash of their own.
            let to = support + "/Trash"
            try? FileManager.default.createDirectory(atPath: to, withIntermediateDirectories: true)
            for p in all { try? FileManager.default.moveItem(atPath: p, toPath: to + "/" + UUID().uuidString) }
            return run(core.command(window: front?.id ?? 0, id: "view.refresh", arg: ""))
        }
        NSWorkspace.shared.recycle(all.map { URL(fileURLWithPath: $0) }) { @Sendable _, e in
            let text = e?.localizedDescription
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    if let text, let c = App.shared.front { c.say(text) }
                    App.shared.send("view.refresh", in: App.shared.front?.id ?? 0)
                }
            }
        }
    }

    private func open(_ path: String, with name: String) {
        let u = URL(fileURLWithPath: path)
        var dir: ObjCBool = false
        FileManager.default.fileExists(atPath: path, isDirectory: &dir)
        // A folder in the usual program would be the Finder.
        let wanted = name.isEmpty && dir.boolValue ? Programs.editors.first ?? "" : name
        guard !wanted.isEmpty else { NSWorkspace.shared.open(u); return }
        guard let app = Programs.find(wanted) else {
            if let c = front { c.say(L("{} isn't installed", wanted)) }
            return
        }
        NSWorkspace.shared.open([u], withApplicationAt: app, configuration: NSWorkspace.OpenConfiguration())
    }

    func copy(_ s: String) {
        board.clearContents()
        board.setString(s, forType: .string)
    }

    // MARK: what only a shell can do

    private func extra(_ w: WindowController?, _ what: String, _ arg: String) {
        switch what {
        case "message": w?.deeper(false); w?.list.draft.focus()
        case "view.find": w?.deeper(false); w?.list.find(true)
        case "shell.fullscreen": w?.window.toggleFullScreen(nil)
        case "shell.minimize": w?.window.miniaturize(nil)
        case "shell.settings": dialogs.settings(w?.window)
        case let s where s.hasPrefix("edit."): if let a = Menus.standard[s] { NSApp.sendAction(a, to: nil, from: nil) }
        default: NSSound.beep()
        }
    }

    func about() {
        if !pretendsKeys { NSApp.activate() }
        NSApp.orderFrontStandardAboutPanel(options: [.credits: NSAttributedString(string: "")])
    }
}

/// Programs a repository can be opened in.
@MainActor enum Programs {
    static let editors = found(["Visionaire", "Visual Studio Code", "Zed", "Cursor", "Sublime Text", "Nova", "BBEdit", "CotEditor", "TextMate", "Xcode", "IntelliJ IDEA", "WebStorm", "PyCharm", "RustRover"])
    static let terminals = found(["Terminal", "iTerm", "Ghostty", "WezTerm", "kitty", "Alacritty", "Warp"])
    private static func found(_ all: [String]) -> [String] { all.filter { find($0) != nil } }

    static func find(_ name: String) -> URL? {
        for d in ["/Applications", "/System/Applications", "/System/Applications/Utilities", NSHomeDirectory() + "/Applications", "/Applications/Utilities"] {
            let u = URL(fileURLWithPath: d).appendingPathComponent(name + ".app")
            if FileManager.default.fileExists(atPath: u.path) { return u }
        }
        return nil
    }
}

/// What git needs of the person's own surroundings: a program started from the
/// Finder has neither their `PATH` nor a way to ask for a password.
enum Surroundings {
    @MainActor static func read() {
        let me = Bundle.main.executablePath ?? CommandLine.arguments[0]
        let words = try? JSONSerialization.data(withJSONObject: Dictionary(uniqueKeysWithValues: Asking.words.map { ($0, L($0)) }))
        let own = [
            "DENDROLITH_ASKS": words.flatMap { String(data: $0, encoding: .utf8) } ?? "{}",
            "GIT_ASKPASS": me, "SSH_ASKPASS": me, "SSH_ASKPASS_REQUIRE": "force",
        ]
        setEnvironment(all: own)
        let shell = ProcessInfo.processInfo.environment["SHELL"] ?? "/bin/zsh"
        DispatchQueue.global(qos: .userInitiated).async {
            let all = login(shell)
            guard !all.isEmpty else { return }
            setEnvironment(all: own.merging(all) { mine, _ in mine })
        }
    }

    /// Asks a login shell, for five seconds at most.
    private static func login(_ shell: String) -> [String: String] {
        let p = Process(), out = Pipe(), mark = "\u{1}"
        p.executableURL = URL(fileURLWithPath: shell)
        p.arguments = ["-l", "-i", "-c", "printf '\\001%s\\001%s\\001' \"$PATH\" \"$SSH_AUTH_SOCK\""]
        p.standardInput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        p.standardOutput = out
        guard (try? p.run()) != nil else { return [:] }
        let stop = DispatchWorkItem { p.terminate() }
        DispatchQueue.global().asyncAfter(deadline: .now() + 5, execute: stop)
        let said = String(decoding: out.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        p.waitUntilExit()
        stop.cancel()
        let parts = said.components(separatedBy: mark)
        guard parts.count >= 4, parts[1].contains("/") else { return [:] }
        var all = ["PATH": parts[1]]
        if !parts[2].isEmpty { all["SSH_AUTH_SOCK"] = parts[2] }
        return all
    }
}
