import AppKit

/// The program tries itself: keys and the pointer go in as the system gives
/// them, in a window that never takes the focus.
@MainActor enum SelfTest {
    static var lines: [String] = [], failed = 0
    private static var began = Date()
    static let env = ProcessInfo.processInfo.environment

    static func begin() {
        App.shared.pretendsKeys = true
        Task { @MainActor in
            await settle()
            began = Date()
            switch env["DENDROLITH_RUN"] ?? "all" {
            case let r where r.hasPrefix("perf"): await Scenario.perf(r)
            case let r: await Scenario.all(only: r == "all" ? nil : r)
            }
            finish()
        }
    }

    private static func finish() {
        lines.append(failed == 0 ? "ALL OK" : "\(failed) FAILED")
        write()
        exit(failed == 0 ? 0 : 1)
    }

    static func write() { try? lines.joined(separator: "\n").appending("\n").write(toFile: env["DENDROLITH_REPORT"]!, atomically: true, encoding: .utf8) }

    static func note(_ s: String) { lines.append(s); write() }

    // MARK: checking

    static var part = ""
    static func check(_ ok: Bool, _ what: String, _ seen: @autoclosure () -> String = "") {
        if ok { lines.append("  ok   \(what)") } else {
            failed += 1
            let s = seen()
            lines.append("  FAIL \(what)\(s.isEmpty ? "" : ": \(s)")")
            shot("fail-\(failed)")
        }
        write()
    }
    static func equal<T: Equatable>(_ a: T, _ b: T, _ what: String) { check(a == b, what, "\(a) instead of \(b)") }

    // MARK: waiting

    static func settle(_ ms: Int = 30) async { try? await Task.sleep(for: .milliseconds(ms)) }
    @discardableResult static func wait(_ seconds: Double = 4, _ until: () -> Bool) async -> Bool {
        let end = Date().addingTimeInterval(seconds)
        while Date() < end {
            if until() { return true }
            await settle(10)
        }
        return until()
    }
    /// Until nothing moves any more.
    static func calm() async { await settle(330) }

    // MARK: what a person does

    static var app: App { .shared }
    static var core: Core { App.shared.core }
    static var w: WindowController { App.shared.front! }
    private static let codes: [String: (UInt16, Int)] = [
        "up": (126, NSUpArrowFunctionKey), "down": (125, NSDownArrowFunctionKey), "left": (123, NSLeftArrowFunctionKey), "right": (124, NSRightArrowFunctionKey), "pageup": (116, NSPageUpFunctionKey), "pagedown": (121, NSPageDownFunctionKey),
        "home": (115, NSHomeFunctionKey), "end": (119, NSEndFunctionKey), "return": (36, 13), "tab": (48, 9), "space": (49, 32), "backspace": (51, 127), "delete": (117, NSDeleteFunctionKey), "esc": (53, 27), "f2": (120, NSF2FunctionKey),
    ]
    private static let letters: [Character: UInt16] = ["a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12, "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "1": 18, "2": 19, "3": 20, "4": 21, "6": 22, "5": 23, "=": 24, "9": 25, "7": 26, "-": 27, "8": 28, "0": 29, "]": 30, "o": 31, "u": 32, "[": 33, "i": 34, "p": 35, "l": 37, "j": 38, "'": 39, "k": 40, ";": 41, "\\": 42, ",": 43, "/": 44, "n": 45, "m": 46, ".": 47, "`": 50]

    static func event(_ k: String, down: Bool = true, in win: NSWindow) -> NSEvent {
        var (mods, letter) = Menus.split(k)
        var code: UInt16 = 0, chars = letter
        if let (c, u) = codes[letter] {
            code = c
            chars = String(UnicodeScalar(u)!)
            if u >= 0xF700 { mods.insert(.function); if (123...126).contains(c) { mods.insert(.numericPad) } }
            if letter == "tab", mods.contains(.shift) { chars = "\u{19}" }
        } else if let c = letter.lowercased().first, let n = letters[c] { code = n }
        // A menu takes backspace only from an event of the system's own kind.
        if mods.contains(.command), letter == "backspace" || codes[letter] == nil && letters[letter.lowercased().first!] != nil, let c = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down) {
            c.flags = CGEventFlags(rawValue: UInt64(mods.rawValue))
            if let e = NSEvent(cgEvent: c) { return e }
        }
        let shown = mods.contains(.shift) && codes[letter] == nil ? letter.uppercased() : chars
        return NSEvent.keyEvent(with: down ? .keyDown : .keyUp, location: .zero, modifierFlags: mods, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: win.windowNumber, context: nil, characters: mods.contains(.control) && codes[letter] == nil ? String(UnicodeScalar(UInt8((letter.lowercased().unicodeScalars.first?.value ?? 64) & 31))) : shown, charactersIgnoringModifiers: shown, isARepeat: false, keyCode: code)!
    }

    /// A key as the system gives it: first to the menus, then to the window.
    static func key(_ k: String, _ times: Int = 1, in win: NSWindow? = nil) async {
        let win = win ?? w.window
        for _ in 0..<times {
            let e = event(k, in: win), (m, l) = Menus.split(k)
            let command = !m.intersection([.command, .control]).isEmpty || (l.hasPrefix("f") && l.count > 1)
            // The system finds who does it by the key window, which tests don't have.
            if command, let i = item(NSApp.mainMenu!, e), i.target == nil, let a = i.action {
                let r = win.firstResponder
                if !((r as? NSTextView)?.tryToPerform(a, with: i) ?? r?.tryToPerform(a, with: i) ?? false) { check(false, "\(k) does something") }
                await settle(5)
                continue
            }
            if command, win.performKeyEquivalent(with: e) || NSApp.mainMenu?.performKeyEquivalent(with: e) == true { await settle(5); continue }
            win.sendEvent(e)
            await settle(3)
        }
        await settle(15)
    }

    private static func item(_ m: NSMenu, _ e: NSEvent) -> NSMenuItem? {
        let f = e.modifierFlags.intersection([.command, .shift, .option, .control])
        for i in m.items {
            if let s = i.submenu, let x = item(s, e) { return x }
            if !i.keyEquivalent.isEmpty, i.keyEquivalentModifierMask == f, i.keyEquivalent.lowercased() == e.characters(byApplyingModifiers: .command)?.lowercased() { return i }
        }
        return nil
    }

    static func type(_ s: String, in win: NSWindow? = nil) async {
        let win = win ?? w.window
        for c in s {
            let e: NSEvent
            switch c {
            case "\n": e = event("return", in: win)
            case "\t": e = event("tab", in: win)
            default:
                let t = String(c)
                e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: c.isUppercase ? .shift : [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: win.windowNumber, context: nil, characters: t, charactersIgnoringModifiers: t, isARepeat: false, keyCode: letters[Character(t.lowercased())] ?? 0)!
            }
            win.sendEvent(e)
            await settle(1)
        }
        await settle(20)
    }

    private static func mouse(_ t: NSEvent.EventType, _ p: NSPoint, _ win: NSWindow, _ clicks: Int, _ mods: NSEvent.ModifierFlags = []) -> NSEvent {
        NSEvent.mouseEvent(with: t, location: p, modifierFlags: mods, timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: win.windowNumber, context: nil, eventNumber: 0, clickCount: clicks, pressure: 1)!
    }

    /// Presses at a place of the window, moves through the others and lets go.
    static func press(_ p: NSPoint, _ through: [NSPoint] = [], clicks: Int = 1, mods: NSEvent.ModifierFlags = [], right: Bool = false, in win: NSWindow? = nil) async {
        let win = win ?? w.window
        for n in 1...clicks {
            // What follows waits in the queue: some parts read it themselves.
            for q in through { NSApp.postEvent(mouse(right ? .rightMouseDragged : .leftMouseDragged, q, win, n, mods), atStart: false) }
            NSApp.postEvent(mouse(right ? .rightMouseUp : .leftMouseUp, through.last ?? p, win, n, mods), atStart: false)
            let down = mouse(right ? .rightMouseDown : .leftMouseDown, p, win, n, mods)
            if w.window === win, w.clicked(down) { NSApp.discardEvents(matching: .any, before: nil); break }
            win.sendEvent(down)
            // What nobody read goes there at once. No real button is down, and
            // when the system looks, as it does when a display changes, it
            // ends the press: what comes later is lost.
            while let e = NSApp.nextEvent(matching: [.leftMouseDragged, .leftMouseUp, .rightMouseDragged, .rightMouseUp], until: .distantPast, inMode: .default, dequeue: true) { NSApp.sendEvent(e) }
            await settle(12)
        }
        await settle(20)
    }
    static func center(_ v: NSView) -> NSPoint { v.convert(NSPoint(x: v.bounds.midX, y: v.bounds.midY), to: nil) }
    static func click(_ v: NSView, clicks: Int = 1, mods: NSEvent.ModifierFlags = []) async { await press(center(v), clicks: clicks, mods: mods, in: v.window) }

    // MARK: finding parts

    static func all<T: NSView>(_ t: T.Type, in v: NSView? = nil) -> [T] {
        let v = v ?? w.root
        return (v as? T).map { [$0] } ?? [] + v.subviews.flatMap { all(t, in: $0) }
    }
    static func button(_ name: String) -> Pressed? { all(Pressed.self).first { $0.accessibilityLabel() == L(name) && !$0.isHiddenOrHasHiddenAncestor } }
    static func field(_ id: String) -> NSTextField? { all(NSTextField.self).first { $0.accessibilityIdentifier() == id } }
    static func menu(_ path: String...) -> NSMenuItem? {
        var m = NSApp.mainMenu, i: NSMenuItem?
        for p in path {
            if let m { m.delegate?.menuNeedsUpdate?(m) }
            i = m?.items.first { $0.title == L(p) || $0.title == p }
            m = i?.submenu
        }
        return i
    }
    /// Picks an item of the menu bar; false if it is off.
    @discardableResult static func pick(_ i: NSMenuItem?) async -> Bool {
        guard let i, let m = i.menu else { check(false, "there is such a menu item"); return false }
        m.update()
        // The system can't tell without a key window, so ask the one who would do it.
        if let a = i.action, i.target == nil {
            var r = w.window.firstResponder
            while let x = r, !x.responds(to: a) { r = x.nextResponder }
            guard r != nil, (r as? NSMenuItemValidation)?.validateMenuItem(i) ?? true else { return false }
        } else if !i.isEnabled {
            return false
        }
        if let a = i.action, i.target == nil {
            if !(w.window.firstResponder?.tryToPerform(a, with: i) ?? false) { NSApp.sendAction(a, to: nil, from: i) }
        } else {
            m.performActionForItem(at: m.index(of: i))
        }
        await settle(20)
        return true
    }

    /// A splitter hears the pointer without a loop of its own.
    static func dragSplitter(_ v: NSView, by: CGFloat) async {
        let p = center(v), win = v.window!
        v.mouseDown(with: mouse(.leftMouseDown, p, win, 1))
        for i in 1...4 { v.mouseDragged(with: mouse(.leftMouseDragged, NSPoint(x: p.x + by * CGFloat(i) / 4, y: p.y), win, 1)); await settle(10) }
        v.mouseUp(with: mouse(.leftMouseUp, NSPoint(x: p.x + by, y: p.y), win, 1))
        await settle(20)
    }

    static func command(_ id: String, _ arg: String = "") async { app.send(id, arg, in: w.id); await settle(15) }
    /// Until git and the threads have nothing to do.
    static func idle(_ seconds: Double = 8) async {
        await settle(15)
        if !(await wait(seconds, { core.isIdle() && w.state.job == 0 && !w.state.loading })) { check(false, "everything ends", "\(w.state.jobTitle) \(w.state.loading)") }
        app.pump()
        await settle(20)
    }

    /// Titles are looked at only in English: a number or a name stands in them.
    static func fits(_ title: String, _ part: String) -> Bool { part.isEmpty || title.contains(part) || env["DENDROLITH_LANGUAGE"] != "en" }

    // MARK: rows

    /// In the middle of a row, from its left edge.
    static func press(_ r: Rows, _ i: Int, x: CGFloat = 90, clicks: Int = 1, mods: NSEvent.ModifierFlags = []) async {
        r.reveal(i)
        await press(r.page.convert(NSPoint(x: x, y: r.y(i) + r.rowHeight / 2), to: nil), clicks: clicks, mods: mods)
    }

    // MARK: pictures

    static func shot(_ name: String, _ win: NSWindow? = nil) {
        guard let dir = env["DENDROLITH_SHOTS"], let v = (win ?? w.window).contentView?.superview else { return }
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        v.layoutSubtreeIfNeeded()
        v.displayIfNeeded()
        CATransaction.flush()
        let image = v.picture(2)
        guard let r = image.representations.first as? NSBitmapImageRep, let d = r.representation(using: .png, properties: [:]) else { return }
        try? d.write(to: URL(fileURLWithPath: dir).appendingPathComponent(name + ".png"))
    }
}

/// Something dragged here from another place.
@MainActor final class Dragged: NSObject, NSDraggingInfo {
    let draggingDestinationWindow: NSWindow?
    let draggingLocation: NSPoint
    let draggingPasteboard = NSPasteboard(name: .init("dendrolith.test.drag"))
    let draggingSource: Any?
    var draggingSourceOperationMask: NSDragOperation { [.copy, .move] }
    var draggedImageLocation: NSPoint { draggingLocation }
    nonisolated var draggedImage: NSImage? { nil }
    var draggingSequenceNumber: Int { 1 }
    var draggingFormation: NSDraggingFormation = .default
    var animatesToDestination = false
    var numberOfValidItemsForDrop = 1
    var springLoadingHighlight: NSSpringLoadingHighlight { .none }
    func slideDraggedImage(to p: NSPoint) {}
    override func namesOfPromisedFilesDropped(atDestination d: URL) -> [String]? { nil }
    func enumerateDraggingItems(options: NSDraggingItemEnumerationOptions, for v: NSView?, classes: [AnyClass], searchOptions: [NSPasteboard.ReadingOptionKey: Any], using f: (NSDraggingItem, Int, UnsafeMutablePointer<ObjCBool>) -> Void) {}
    func resetSpringLoading() {}

    /// `at` is a place in the view.
    init(_ to: NSView, _ at: CGPoint, from: Any? = nil, _ fill: (NSPasteboard) -> Void) {
        draggingDestinationWindow = to.window
        draggingLocation = to.convert(at, to: nil)
        draggingSource = from
        super.init()
        draggingPasteboard.clearContents()
        fill(draggingPasteboard)
    }
}
