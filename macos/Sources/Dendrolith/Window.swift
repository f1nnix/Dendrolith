import AppKit
import Islands

final class MainWindow: NSWindow {
    let id: UInt32
    init(id: UInt32, frame: CGRect) {
        self.id = id
        super.init(contentRect: frame, styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView], backing: .buffered, defer: false)
        titlebarAppearsTransparent = true
        titleVisibility = .hidden
        titlebarSeparatorStyle = .none
        isMovableByWindowBackground = false
        isReleasedWhenClosed = false
        tabbingMode = .disallowed
        collectionBehavior = [.fullScreenPrimary]
        contentMinSize = NSSize(width: Island.Window.minWidth, height: Island.Window.minHeight)
        acceptsMouseMovedEvents = true
    }

    // Tests work in a window that never takes the keyboard from a person.
    override var isKeyWindow: Bool { App.shared.pretendsKeys || super.isKeyWindow }
    override var canBecomeKey: Bool { !App.shared.pretendsKeys }
    override var canBecomeMain: Bool { !App.shared.pretendsKeys }

    override func performKeyEquivalent(with e: NSEvent) -> Bool {
        // Words being written have their own backspace and arrows with a command.
        if [51, 123, 124, 125, 126].contains(e.keyCode), e.modifierFlags.contains(.command), !e.modifierFlags.contains(.option), let t = firstResponder as? NSTextView, !t.string.isEmpty {
            t.keyDown(with: e)
            return true
        }
        if super.performKeyEquivalent(with: e) { return true }
        let f = e.modifierFlags.intersection([.command, .shift, .option, .control])
        // The Latin letter of the key, whatever the layout.
        let c = e.characters(byApplyingModifiers: .command)?.lowercased() ?? ""
        if f == [.command, .shift], c == "p" { App.shared.send("palette.commands", in: id); return true }
        if f == .control, e.keyCode == 48 { App.shared.send("go.next", in: id); return true }
        if f == [.control, .shift], e.keyCode == 48 { App.shared.send("go.prev", in: id); return true }
        return false
    }
}

/// A window and all in it. The core says what it shows; this one puts it there.
@MainActor final class WindowController: NSObject, NSWindowDelegate {
    let id: UInt32
    let window: MainWindow
    private(set) var state: WindowState
    let root = Root()
    let side: SidePanel, list: ListPanel, content: ContentPanel
    private let welcome: WelcomeView
    private let sideLine = Splitter(), listLine = Splitter(), line = Area { $0.line }
    private let host = Host()
    let palette: Palette
    let toast = Toast()
    func say(_ s: String) { toast.say(s, in: root, over: content) }
    private var sideWidth = WindowController.kept("side", Island.Window.sidebar)
    /// Between the tokens of the narrowest and the widest: messages are written in it.
    private static let usual = (Island.Window.listMin + Island.Window.listMax) / 2
    private var listWidth = WindowController.kept("list", WindowController.usual)
    private var full = false, closing = false, settled = false
    /// Without room for both the content comes over the list.
    private(set) var isNarrow = false, isDeep = false
    private var observers: [NSObjectProtocol] = []
    private var step: CGFloat?, placing = false
    private let lights = Lights()

    private static func kept(_ k: String, _ usual: CGFloat) -> CGFloat { CGFloat(App.shared.keeps?.object(forKey: k) as? Double ?? Double(usual)) }

    final class Root: NSView, Painted {
        var place: () -> Void = {}
        override var isFlipped: Bool { true }
        init() {
            super.init(frame: .zero)
            wantsLayer = true
            layerContentsRedrawPolicy = .never
            registerForDraggedTypes([.fileURL])
        }
        required init?(coder: NSCoder) { fatalError() }
        override var wantsUpdateLayer: Bool { true }
        override func updateLayer() {}
        func repaint() { layer?.backgroundColor = Look.now.paint.background }
        override func layout() { super.layout(); place() }

        // A folder that is let go over the window is opened.
        private func folder(_ s: any NSDraggingInfo) -> String? {
            (s.draggingPasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL])?.first { $0.hasDirectoryPath }?.path
        }
        override func draggingEntered(_ s: any NSDraggingInfo) -> NSDragOperation { folder(s) == nil ? [] : .generic }
        override func performDragOperation(_ s: any NSDraggingInfo) -> Bool {
            guard let p = folder(s), let w = window as? MainWindow else { return false }
            App.shared.run(App.shared.core.open(window: w.id, path: p))
            return true
        }
    }

    /// The one card all panels are in.
    final class Host: Area {
        init() {
            super.init { $0.host }
            layer?.cornerRadius = Island.Radius.host
            layer?.cornerCurve = .continuous
            layer?.masksToBounds = true
            layer?.borderWidth = Island.Stroke.line
        }
        required init?(coder: NSCoder) { fatalError() }
        override func repaint() { super.repaint(); layer?.borderColor = Look.now.paint.line }
    }

    init(_ s: WindowState, frame: String) {
        id = s.id
        state = s
        let id = s.id
        var r = NSRectFromString(frame)
        let known = r.width > 100
        if !known { r = CGRect(x: 0, y: 0, width: 1180, height: 760) }
        window = MainWindow(id: id, frame: r)
        side = SidePanel(id)
        list = ListPanel(id)
        content = ContentPanel(id)
        welcome = WelcomeView(id)
        palette = Palette(id)
        super.init()
        window.delegate = self
        window.contentView = root
        for v in [side, host, sideLine] as [NSView] { root.addSubview(v) }
        for v in [list, content, line, listLine, welcome] as [NSView] { host.addSubview(v) }
        root.place = { [weak self] in self?.place() }
        sideLine.value = { [weak self] in self?.side.frame.width ?? 0 }
        sideLine.drag = { [weak self] w in
            guard let self else { return }
            self.sideWidth = min(max(w, Island.Window.sidebarMin), Island.Window.sidebarMax)
            App.shared.keeps?.set(Double(self.sideWidth), forKey: "side")
            self.root.needsLayout = true
        }
        sideLine.reset = { [weak self] in self?.sideLine.drag(Island.Window.sidebar) }
        listLine.value = { [weak self] in self?.list.frame.width ?? 0 }
        listLine.drag = { [weak self] w in
            guard let self else { return }
            self.listWidth = min(max(w, Island.Window.listMin), Island.Window.listMax)
            App.shared.keeps?.set(Double(self.listWidth), forKey: "list")
            self.root.needsLayout = true
        }
        listLine.reset = { [weak self] in self?.listLine.drag(Self.usual) }
        if known, NSScreen.screens.contains(where: { $0.visibleFrame.intersects(r) }) {
            window.setFrame(r, display: false)
        } else if let k = App.shared.front?.window, k.isVisible {
            window.setFrameTopLeftPoint(window.cascadeTopLeft(from: NSPoint(x: k.frame.minX + 24, y: k.frame.maxY - 24)))
        } else {
            window.center()
        }
        watch()
        update(s)
        root.repaintAll()
        root.layoutSubtreeIfNeeded()
        settled = true
        if s.place == "welcome" { welcome.focus() } else { list.focus() }
    }

    // MARK: what is shown

    func update(_ s: WindowState) {
        let old = state
        state = s
        Motion.still { window.title = s.title.isEmpty ? "Dendrolith" : s.title }
        window.backgroundColor = Look.now.color(\.background)
        let shape = old.sidebar != s.sidebar || (old.place == "welcome") != (s.place == "welcome")
        // Another place begins with its list.
        if old.place != s.place || old.title != s.title { isDeep = false }
        if s.place == "welcome" { welcome.show(animated: settled) } else {
            side.show(s, animated: settled)
            list.show(s, animated: settled)
            content.show(s, animated: settled)
        }
        if shape || !settled {
            if settled {
                if !old.sidebar, s.sidebar { widen() }
                Motion.move { self.place(); self.root.layoutSubtreeIfNeeded() }
                if s.place == "welcome" { welcome.focus() } else if old.place == "welcome" { list.focus() }
            } else { place() }
        }
        overlay(s)
    }

    private func overlay(_ s: WindowState) {
        guard let p = s.palette else {
            if palette.state != nil {
                palette.hide()
                if let v = before, v.window === window { window.makeFirstResponder(v) } else { list.focus() }
                before = nil
            }
            return
        }
        if palette.state == nil {
            // A field's own editor isn't who had the keys.
            let r = window.firstResponder
            before = ((r as? NSTextView)?.isFieldEditor == true ? (r as? NSTextView)?.delegate as? NSView : r as? NSView)
        }
        if palette.superview == nil { root.addSubview(palette) }
        palette.show(p)
    }
    /// Who gets the keys back.
    private weak var before: NSView?

    /// The sidebar that was asked for gets its room, if the screen has it.
    private func widen() {
        let need = Island.Window.sidebarNeeds, most = window.screen?.visibleFrame ?? window.frame
        guard !full, need > window.frame.width, need <= most.width else { return }
        var f = window.frame
        f.size.width = need
        f.origin.x = min(f.origin.x, most.maxX - need)
        window.setFrame(f, display: true, animate: false)
    }

    /// In a narrow window: to the content, or back to the list.
    func deeper(_ on: Bool) {
        guard isDeep != on else { return }
        isDeep = on
        guard isNarrow else { return }
        Motion.move { self.place(); self.root.layoutSubtreeIfNeeded() }
        if !on { list.focus() } else { content.page.focus() }
    }

    // MARK: places

    /// What isn't seen isn't there for the pointer and VoiceOver either, once it has gone.
    private func seen(_ v: NSView, _ on: Bool) {
        if on { v.isHidden = false }
        v.alphaValue = on ? 1 : 0
        guard !on, !v.isHidden else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + Island.Motion.move * 1.4) { MainActor.assumeIsolated { if v.alphaValue == 0 { v.isHidden = true } } }
    }

    private func place() {
        let all = root.bounds, gap = Island.Window.gap
        guard all.width > 0 else { return }
        let first = state.place == "welcome"
        // The sidebar gives way, then goes.
        let room = all.width - gap * 3 - Island.Window.listMin - Island.Window.contentMin
        let hasSide = state.sidebar && !first && all.width >= Island.Window.sidebarNeeds
        let sw = min(sideWidth, max(room, Island.Window.sidebarMin))
        side.frame = CGRect(x: hasSide ? gap : -sw - gap, y: gap, width: sw, height: all.height - gap * 2)
        seen(side, hasSide)
        let x = hasSide ? gap * 2 + sw : gap
        let h = CGSize(width: all.width - x - gap, height: all.height - gap * 2)
        host.frame = CGRect(origin: CGPoint(x: x, y: gap), size: h)
        sideLine.frame = CGRect(x: x - gap - 1, y: Island.Window.lightsCenter * 2, width: hasSide ? Island.Window.splitter : 0, height: max(all.height - Island.Window.lightsCenter * 2, 0))

        welcome.frame = CGRect(origin: .zero, size: h)
        seen(welcome, first)
        isNarrow = h.width < Island.Window.listMin + Island.Window.contentMin
        content.alone = isNarrow
        let lead = hasSide || full ? Island.Button.edge : max(Island.Button.edge, Island.Window.lightsRoom - gap)
        list.lead = lead
        content.lead = isNarrow ? lead : Island.Button.edge
        if isNarrow {
            list.frame = CGRect(x: isDeep ? -h.width / 4 : 0, y: 0, width: h.width, height: h.height)
            content.frame = CGRect(x: isDeep ? 0 : h.width, y: 0, width: h.width, height: h.height)
            line.frame = CGRect(x: h.width, y: 0, width: 0, height: h.height)
            listLine.frame = .zero
            seen(list, !isDeep && !first)
            seen(content, isDeep && !first)
        } else {
            let lw = min(listWidth, h.width - Island.Window.contentMin)
            list.frame = CGRect(x: 0, y: 0, width: lw, height: h.height)
            line.frame = CGRect(x: lw, y: 0, width: Island.Stroke.line, height: h.height)
            content.frame = CGRect(x: lw + Island.Stroke.line, y: 0, width: h.width - lw - Island.Stroke.line, height: h.height)
            listLine.frame = CGRect(x: lw - (Island.Window.splitter / 2).rounded(.down), y: 0, width: Island.Window.splitter, height: h.height)
            seen(list, !first)
            seen(content, !first)
        }
        line.isHidden = first
        listLine.isHidden = first || isNarrow
        buttons()
        if palette.superview != nil, palette.state != nil { palette.place(fresh: false) }
    }

    // MARK: the window's own three buttons

    private func watch() {
        lights.place = { [weak self] in self?.buttons() }
        window.standardWindowButton(.closeButton)?.superview?.superview?.superview?.addSubview(lights)
        let c = NotificationCenter.default
        func on(_ n: Notification.Name, _ o: AnyObject?, _ f: @escaping @MainActor () -> Void) {
            observers.append(c.addObserver(forName: n, object: o, queue: nil) { _ in MainActor.assumeIsolated(f) })
        }
        let all = [.closeButton, .miniaturizeButton, .zoomButton].compactMap { window.standardWindowButton($0) }
        for v in all + [all.first?.superview, all.first?.superview?.superview].compactMap({ $0 }) {
            v.postsFrameChangedNotifications = true
            on(NSView.frameDidChangeNotification, v) { [weak self] in
                guard let self, !self.placing else { return }
                self.buttons()
                // The one that is being placed now gets its layer moved after this.
                self.lights.needsLayout = true
            }
        }
        on(Look.changed, nil) { [weak self] in self?.repaint() }
    }

    private func buttons() {
        guard !placing, !window.styleMask.contains(.fullScreen) else { return }
        let all = [.closeButton, .miniaturizeButton, .zoomButton].compactMap { window.standardWindowButton($0) }
        guard all.count == 3, let bar = all[0].superview, let box = bar.superview, let whole = box.superview else { return }
        placing = true
        defer { placing = false }
        // AppKit places them anew at every change of the title, and would let them slide back.
        Motion.still {
            // The box they are in grows with them, or their lower part takes no clicks.
            let mid = Island.Window.lightsCenter
            let f = NSRect(x: box.frame.minX, y: whole.bounds.height - 2 * mid, width: box.frame.width, height: 2 * mid)
            if box.frame != f { box.frame = f }
            if bar.frame != box.bounds { bar.frame = box.bounds }
            let step = step ?? all[1].frame.midX - all[0].frame.midX
            self.step = step
            for (i, b) in all.enumerated() {
                let o = NSPoint(x: mid + CGFloat(i) * step - b.frame.width / 2, y: mid - b.frame.height / 2)
                if let l = b.layer, abs(l.frame.minX - o.x) > 0.1 || b.frame.origin != o {
                    b.setFrameOrigin(NSPoint(x: o.x + 1, y: o.y))
                    b.setFrameOrigin(o)
                }
                b.layer?.removeAllAnimations()
            }
        }
    }

    private func repaint() {
        if window.isVisible { Motion.cross(root.layer, Island.Motion.leave) }
        window.backgroundColor = Look.now.color(\.background)
        root.repaintAll()
        palette.repaintAll()
        root.needsLayout = true
    }

    // MARK: doing

    /// The keys go round: list, message, page, and the sidebar.
    func tab(back: Bool) {
        let r = window.firstResponder
        var stops: [(NSResponder?, () -> Void)] = [(list.rows.page, { self.deeper(false); self.list.focus() })]
        if state.place == "changes" { stops.append((list.draft.body, { self.list.draft.focus() })) }
        stops.append((content.page.sheet, { self.deeper(true); self.content.page.focus() }))
        if !side.isHidden { stops += [(side.repos.rows.page, focusSide), (side.places.rows.page, { self.window.makeFirstResponder(self.side.places.rows.page) })] }
        let now = stops.firstIndex { $0.0 === r } ?? (back ? 0 : -1)
        stops[(now + (back ? -1 : 1) + stops.count) % stops.count].1()
    }
    func focusSide() { if !side.isHidden { window.makeFirstResponder(side.repos.rows.page) } }

    func windowDidBecomeKey(_ n: Notification) {
        App.shared.ahead = id
        App.shared.send("window.front", in: id)
        buttons()
    }
    func windowDidResignKey(_ n: Notification) { buttons() }
    func windowDidResize(_ n: Notification) { buttons(); keepFrame() }
    func windowDidMove(_ n: Notification) { keepFrame() }
    func windowWillEnterFullScreen(_ n: Notification) { full = true; Motion.move { self.place() } }
    func windowWillExitFullScreen(_ n: Notification) { full = false; Motion.move { self.place() } }
    func windowDidExitFullScreen(_ n: Notification) { buttons() }

    private var framing: Timer?
    private func keepFrame() {
        guard settled, !full else { return }
        framing?.invalidate()
        framing = Timer.scheduledTimer(withTimeInterval: 0.4, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.closing else { return }
                App.shared.send("window.frame", NSStringFromRect(self.window.frame), in: self.id)
            }
        }
    }

    func windowShouldClose(_ w: NSWindow) -> Bool {
        if closing { return true }
        App.shared.send("file.close", in: id)
        return false
    }

    func close() {
        closing = true
        framing?.invalidate()
        observers.forEach(NotificationCenter.default.removeObserver)
        observers = []
        window.delegate = nil
        window.close()
    }

    /// A click beside the palette closes it.
    func clicked(_ e: NSEvent) -> Bool {
        guard palette.superview != nil, palette.state != nil else { return false }
        if palette.frame.contains(root.convert(e.locationInWindow, from: nil)) { return false }
        App.shared.send("palette.close", in: id)
        return true
    }
}

/// Is laid out after AppKit has placed the window's buttons, and before that is seen.
private final class Lights: NSView {
    var place: () -> Void = {}
    override func layout() { super.layout(); place() }
}
