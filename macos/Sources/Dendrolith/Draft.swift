import AppKit
import Islands

/// The message, where it goes, and the button.
final class DraftView: Area, NSTextViewDelegate {
    private let id: UInt32
    private let line = Area { $0.line }, goes = GoesView()
    let subject: Field
    private let count = Label(.number, \.dim)
    private let box = Area { $0.row }, scroll = NSScrollView(), hint = Label(.row, \.faint)
    let body = BodyText()
    let button: MainButton
    private let amend: BarButton, more: BarButton
    private(set) var state: DraftState?
    private var stamp: UInt64 = .max
    private static let gap: CGFloat = 8

    final class BodyText: NSTextView {
        var step: (Bool) -> Void = { _ in }
        override func insertTab(_ s: Any?) { step(false) }
        override func insertBacktab(_ s: Any?) { step(true) }
        override func cancelOperation(_ s: Any?) { step(true) }
        // The core has the text: undo of a whole repository isn't undo of letters.
        override var acceptableDragTypes: [NSPasteboard.PasteboardType] { [.string] }
    }

    init(_ id: UInt32) {
        self.id = id
        subject = Field("", role: .row)
        button = MainButton("") { App.shared.send("commit.now", in: id) }
        amend = BarButton("clock.arrow.circlepath", L("Change the Last Commit")) { App.shared.send("commit.amend", in: id) }
        more = BarButton("ellipsis", L("More")) {}
        super.init()
        layer?.masksToBounds = true
        for v in [line, goes, subject, count, box, amend, more, button] as [NSView] { addSubview(v) }
        box.layer?.cornerRadius = Island.Radius.control
        box.layer?.cornerCurve = .continuous
        for v in [scroll, hint] as [NSView] { box.addSubview(v) }
        hint.stringValue = L("Description")
        subject.input.setAccessibilityIdentifier("subject")
        body.setAccessibilityIdentifier("body")
        body.setAccessibilityLabel(L("Description"))
        body.isRichText = false
        body.allowsUndo = true
        body.drawsBackground = false
        body.isVerticallyResizable = true
        body.autoresizingMask = [.width]
        body.textContainerInset = NSSize(width: 3, height: 5)
        body.textContainer?.widthTracksTextView = true
        body.isAutomaticQuoteSubstitutionEnabled = false
        body.isAutomaticDashSubstitutionEnabled = false
        body.isAutomaticTextReplacementEnabled = false
        body.isContinuousSpellCheckingEnabled = false
        body.delegate = self
        body.step = { [weak self] back in
            guard let self else { return }
            if back { self.focus() } else { App.shared.window(id)?.tab(back: false) }
        }
        scroll.documentView = body
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        subject.changed = { [weak self] _ in self?.typed() }
        subject.key = { [weak self] k in
            guard let self else { return false }
            switch k {
            case "insertTab:", "moveDown:", "insertNewline:": self.window?.makeFirstResponder(self.body)
            case "insertBacktab:", "moveUp:", "cancelOperation:": App.shared.window(id)?.list.focus()
            default: return false
            }
            return true
        }
        more.opensMenu = true
        more.press = { [weak self] in
            guard let self else { return }
            let m = Menus.shared.menu([("Commit and Push", "commit.push"), ("", ""), ("Sign Off", "commit.signoff"), ("Skip Hooks", "commit.bare"), ("Take the Pointer into Parents", "set.pointers"), ("", ""), ("Stage All", "file.stage-all"), ("Unstage All", "file.unstage-all"), ("Stash…", "stash.save"), ("", ""), ("Undo Last Commit", "commit.undo")], window: id)
            m.popUp(positioning: nil, at: NSPoint(x: 0, y: -4), in: self.more)
        }
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }

    override func repaint() {
        super.repaint()
        body.font = Island.Text.row.native
        body.textColor = Look.now.color(\.text)
        body.insertionPointColor = Look.now.color(\.accent)
        goes.needsDisplay = true
    }

    /// True when it takes another room.
    func show(_ s: DraftState, on: Bool, animated: Bool) -> Bool {
        guard on else { return false }
        let old = state
        state = s
        if stamp != s.stamp {
            stamp = s.stamp
            subject.text = s.subject
            if body.string != s.body { body.string = s.body }
        }
        subject.hint = s.hint
        button.text = s.button
        button.isEnabled = s.ready
        amend.isEnabled = s.canAmend
        amend.isOn = s.amend
        more.isOn = s.signoff || s.bare
        hint.isHidden = !body.string.isEmpty
        counted()
        goes.show(s.goes)
        return old == nil || (old!.goes.count > 1 || old!.goes.first?.pointer == true) != hasGoes
    }

    private func counted() {
        let n = subject.text.count
        // Longer than git and its sites show in one line.
        count.stringValue = n > 50 ? String(n) : ""
        count.ink = n > 72 ? \.error : \.dim
        subject.room = n > 50 ? count.wide + 4 : 0
        needsLayout = true
    }

    private func typed() {
        hint.isHidden = !body.string.isEmpty
        counted()
        App.shared.run(App.shared.core.draft(window: id, subject: subject.text, body: body.string))
    }
    func textDidChange(_ n: Notification) {
        if body.hasMarkedText() { return }
        typed()
        let new = tall
        if new != box.frame.height { Motion.move { App.shared.window(self.id)?.list.needsLayout = true; App.shared.window(self.id)?.list.layoutSubtreeIfNeeded() } }
    }

    func focus() { subject.focus(); subject.input.currentEditor()?.selectedRange = NSRange(location: subject.text.utf16.count, length: 0) }

    private var hasGoes: Bool { (state?.goes.count ?? 0) > 1 || state?.goes.first?.pointer == true }
    /// From three lines to eight.
    private var tall: CGFloat {
        let one: CGFloat = 16
        guard let m = body.layoutManager, let t = body.textContainer else { return one * 3 + 10 }
        m.ensureLayout(for: t)
        return min(max(m.usedRect(for: t).height, one * 3), one * 8) + 10
    }

    func height(_ w: CGFloat) -> CGFloat {
        Self.gap + 2 + (hasGoes ? goes.height(w - Island.Find.inset * 2) + 6 : 0) + Island.Button.height + 6 + tall + Self.gap + MainButton.tall + Island.Find.inset
    }
    override func layout() {
        super.layout()
        let w = bounds.width, x = Island.Find.inset, full = w - x * 2
        guard full > 0 else { return }
        line.frame = CGRect(x: 0, y: 0, width: w, height: Island.Stroke.line)
        var y = Self.gap + 2
        goes.alphaValue = hasGoes ? 1 : 0
        let gh = goes.height(full)
        goes.frame = CGRect(x: x, y: y, width: full, height: gh)
        if hasGoes { y += gh + 6 }
        subject.frame = CGRect(x: x, y: y, width: full, height: Island.Button.height)
        let ch = count.intrinsicContentSize.height
        count.frame = CGRect(x: x + full - count.wide - 7, y: y + ((Island.Button.height - ch) / 2).rounded(), width: count.wide, height: ch)
        y += Island.Button.height + 6
        let h = tall
        box.frame = CGRect(x: x, y: y, width: full, height: h)
        scroll.frame = box.bounds
        hint.frame = CGRect(x: 8, y: 5, width: full - 16, height: hint.intrinsicContentSize.height)
        y += h + Self.gap
        let by = y + ((MainButton.tall - Island.Button.height) / 2).rounded()
        amend.frame = CGRect(x: x - 4, y: by, width: Island.Button.width, height: Island.Button.height)
        more.frame = CGRect(x: x - 4 + Island.Button.step, y: by, width: Island.Button.width, height: Island.Button.height)
        let least = x + Island.Button.step * 2
        let bw = min(button.wide, w - x - least)
        button.frame = CGRect(x: w - x - bw, y: y, width: bw, height: MainButton.tall)
    }
}

/// Repositories a commit goes to, the first one first: from the inside out.
final class GoesView: NSView, Painted {
    private var all: [GoesTo] = []
    override var isFlipped: Bool { true }
    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        setAccessibilityElement(true)
        setAccessibilityRole(.staticText)
    }
    required init?(coder: NSCoder) { fatalError() }
    func repaint() { needsDisplay = true }

    func show(_ g: [GoesTo]) {
        guard g != all else { return }
        all = g
        toolTip = g.map { $0.pointer ? L("{}: the pointer to what is inside", $0.name) : $0.branch.isEmpty ? $0.name : "\($0.name): \($0.branch)" }.joined(separator: "\n")
        setAccessibilityLabel(L("The commit goes to {}", g.map(\.name).joined(separator: ", ")))
        Motion.cross(layer)
        needsDisplay = true
    }
    private static let row: CGFloat = 18
    private func walk(_ w: CGFloat, _ put: (GoesTo, CGPoint, CGFloat, Bool) -> Void) -> CGFloat {
        var x: CGFloat = 4, y: CGFloat = 0
        for (i, g) in all.enumerated() {
            let t = min(NSAttributedString(string: g.name, attributes: [.font: Island.Text.small.native]).size().width, 140), own = 12 + ceil(t) + (i < all.count - 1 ? 18 : 0)
            if x + own > w, x > 4 { x = 4; y += Self.row }
            put(g, CGPoint(x: x, y: y), ceil(t), i < all.count - 1)
            x += own
        }
        return y + Self.row
    }
    func height(_ w: CGFloat) -> CGFloat { min(walk(w) { _, _, _, _ in }, Self.row * 3) }

    override func draw(_ r: NSRect) {
        guard let c = NSGraphicsContext.current?.cgContext else { return }
        let p = Look.now.paint
        _ = walk(bounds.width) { g, at, w, more in
            let dot = CGRect(x: at.x, y: at.y + Self.row / 2 - 3.5, width: 7, height: 7), color = p.facet(Int(g.color))
            Pen.round(dot, 3.5, color, in: c)
            // Only its pointers are committed there.
            if g.pointer { Pen.round(dot.insetBy(dx: 1.5, dy: 1.5), 2, p.host, in: c) }
            Pen.write(g.name, .small, g.pointer ? p.dim : p.text, x: at.x + 12, y: at.y, height: Self.row, width: w + 1, in: c)
            if more { Pen.icon("chevron.right", Island.Icon.small - 1, p.dim, weight: .semibold, mid: CGPoint(x: at.x + 12 + w + 9, y: at.y + Self.row / 2), in: c) }
        }
    }
}
