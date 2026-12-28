import AppKit
import Islands

/// The way to everything: a field and rows, over the window.
final class Palette: NSView, Painted {
    private let id: UInt32
    private let field = Field("", icon: "magnifyingglass", plain: true, role: .field)
    private let box = Area { $0.floating }, list = Rows(), line = Area { $0.line }
    private let shadow_ = Quiet()
    private(set) var state: PaletteState?

    init(_ id: UInt32) {
        self.id = id
        super.init(frame: .zero)
        wantsLayer = true
        layer?.addSublayer(shadow_)
        box.layer?.masksToBounds = true
        box.layer?.cornerCurve = .continuous
        box.layer?.cornerRadius = Island.Radius.palette
        box.layer?.borderWidth = Island.Stroke.hairline
        addSubview(box)
        for v in [field, line, list] as [NSView] { box.addSubview(v) }
        field.lead = Island.Palette.text
        field.changed = { App.shared.send("palette.query", $0, in: id) }
        field.key = { [weak self] k in self?.key(k) ?? false }
        field.input.setAccessibilityIdentifier("palette")
        list.rowHeight = Island.Palette.row
        list.inset = Island.Palette.inset
        list.pickedColor = \.picked
        list.name = { [weak self] i in self?.state.map { "\($0.rows[i].id) \($0.rows[i].arg)" } ?? "" }
        list.mark = { [weak self] i in self?.state?.rows[i].hashValue ?? 0 }
        list.isPicked = { [weak self] i in self?.state.map { Int($0.picked) == i } ?? false }
        list.says = { [weak self] i in self?.state.map { ($0.rows[i].title, $0.rows[i].detail) } ?? ("", "") }
        list.paint = { [weak self] i, r, c in if let s = self?.state, i < s.rows.count { Palette.paint(s.rows[i], r, c) } }
        list.press = { i, _, _ in
            App.shared.send("palette.pick", String(i), in: id)
            App.shared.send("palette.take", in: id)
        }
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }
    override var isFlipped: Bool { true }

    func repaint() {
        shadow_.shadowColor = NSColor.black.cgColor
        shadow_.backgroundColor = Look.now.paint.floating
        box.layer?.borderColor = Look.now.paint.line
    }

    private static func symbol(_ i: String) -> String {
        switch i {
        case "repo": "cube"
        case "folder": "folder"
        case "branch": "arrow.triangle.branch"
        case "remote": "cloud"
        case "file": "doc"
        case "on": "checkmark"
        default: ""
        }
    }

    private static func paint(_ s: PaletteRow, _ r: CGRect, _ c: CGContext) {
        let p = Look.now.paint, icon = symbol(s.icon)
        if !icon.isEmpty { Pen.icon(icon, Island.Icon.row, s.icon == "on" ? p.accent : p.dim, mid: CGPoint(x: Island.Palette.text - 17, y: r.midY), in: c) }
        var end = r.width - Island.Palette.inset - Island.Row.count
        if !s.key.isEmpty { end -= Pen.write(Menus.pretty(s.key), .number, p.dim, x: end, y: 0, height: r.height, width: 90, right: true, in: c) + 10 }
        // Letters by their place among characters, as the core counts them.
        let font = Island.Text.row.native, t = NSMutableAttributedString(string: s.title, attributes: [.init(kCTFontAttributeName as String): font, .init(kCTForegroundColorAttributeName as String): p.text])
        if !s.hits.isEmpty {
            var units = 0
            let wanted = Set(s.hits)
            for (k, u) in s.title.unicodeScalars.enumerated() {
                let n = u.utf16.count
                if wanted.contains(UInt32(k)) { t.addAttribute(.init(kCTFontAttributeName as String), value: Island.Text.rowStrong.native, range: NSRange(location: units, length: n)) }
                units += n
            }
        }
        let x = Island.Palette.text
        let w = Pen.put(CTLineCreateWithAttributedString(t), font as CTFont, p.text, x: x, y: 0, height: r.height, width: end - x, in: c)
        if end - x - w > 40 { Pen.write(s.detail, .small, p.dim, x: x + w + 10, y: 0, height: r.height, width: end - x - w - 10, middle: true, in: c) }
    }

    private func key(_ k: String) -> Bool {
        switch k {
        case "moveDown:": App.shared.send("palette.step", "1", in: id)
        case "moveUp:": App.shared.send("palette.step", "-1", in: id)
        case "pageDown:", "scrollPageDown:": App.shared.send("palette.pick", String(min(Int(state?.picked ?? 0) + 10, (state?.rows.count ?? 1) - 1)), in: id)
        case "pageUp:", "scrollPageUp:": App.shared.send("palette.pick", String(max(Int(state?.picked ?? 0) - 10, 0)), in: id)
        case "moveToBeginningOfDocument:": App.shared.send("palette.pick", "0", in: id)
        case "moveToEndOfDocument:": App.shared.send("palette.pick", "100000", in: id)
        case "insertNewline:", "insertTab:": App.shared.send("palette.take", in: id)
        case "cancelOperation:": App.shared.send("palette.close", in: id)
        default: return false
        }
        return true
    }

    func show(_ s: PaletteState) {
        let fresh = state == nil || state?.mode != s.mode, others = state?.rows != s.rows
        state = s
        if fresh {
            field.hint = s.hint
            field.text = s.query
        }
        if others || fresh { list.show(s.rows.count, animated: false) } else { list.pick() }
        place(fresh: fresh)
        list.reveal(Int(s.picked))
        if fresh {
            alphaValue = 0
            Motion.fade(Island.Motion.appear) { animator().alphaValue = 1 }
            if let l = layer { Motion.slide(l, "position.y", from: -6, spring: false, Island.Motion.appear) }
            field.focus()
        }
    }

    func hide() {
        state = nil
        list.show(0, animated: false)
        Motion.fade { animator().alphaValue = 0 } done: { [weak self] in if self?.state == nil { self?.removeFromSuperview() } }
    }

    func place(fresh: Bool) {
        guard let s = state, let all = superview?.bounds else { return }
        let w = min(Island.Palette.width, all.width - 40), top = max(min(all.height * 0.12, 90), 46)
        let most = min(Island.Palette.listMax, all.height - top - Island.Palette.head - 40), h = min(CGFloat(s.rows.count) * Island.Palette.row, most)
        let r = CGRect(x: ((all.width - w) / 2).rounded(), y: top, width: w, height: Island.Palette.head + (h > 0 ? h + Island.Palette.inset * 2 : 0))
        guard r != frame else { return }
        let apply = {
            self.frame = r
            self.needsLayout = true
            self.layoutSubtreeIfNeeded()
        }
        if fresh { Motion.still(apply) } else { Motion.move(apply) }
    }

    override func layout() {
        super.layout()
        let s = Island.Shadow.palette, n = state?.rows.count ?? 0
        box.frame = bounds
        shadow_.frame = bounds
        shadow_.cornerRadius = Island.Radius.palette
        shadow_.shadowOpacity = Float(s.opacity)
        shadow_.shadowRadius = s.radius
        shadow_.shadowOffset = CGSize(width: 0, height: s.y)
        let head = Island.Palette.head, pad = Island.Palette.inset
        field.frame = CGRect(x: 0, y: 0, width: bounds.width, height: head)
        line.frame = CGRect(x: 0, y: head - Island.Stroke.hairline, width: bounds.width, height: n == 0 ? 0 : Island.Stroke.hairline)
        list.frame = CGRect(x: 0, y: head + (n == 0 ? 0 : pad), width: bounds.width, height: max(bounds.height - head - pad * 2, 0))
    }
}

/// Says what happened where it can't be seen.
final class Toast: NSView, Painted {
    private let label = Label(.small)
    private var ends: Timer?

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = Island.Radius.floating
        layer?.cornerCurve = .continuous
        layer?.borderWidth = Island.Stroke.hairline
        let s = Island.Shadow.menu
        shadow = NSShadow()
        layer?.shadowOpacity = Float(s.opacity)
        layer?.shadowRadius = s.radius
        layer?.shadowOffset = CGSize(width: 0, height: -s.y)
        addSubview(label)
        setAccessibilityIdentifier("toast")
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }
    override var isFlipped: Bool { true }
    override func hitTest(_ p: NSPoint) -> NSView? { nil }
    func repaint() {
        layer?.backgroundColor = Look.now.paint.floating
        layer?.borderColor = Look.now.paint.line
    }
    var text: String { label.stringValue }

    /// In the middle of the page: in the window's it would lie on the button that commits.
    func say(_ s: String, in v: NSView, over page: NSView) {
        let new = superview == nil || alphaValue == 0
        let room = page.window != nil && !page.isHiddenOrHasHiddenAncestor && page.bounds.width > 200 ? page.convert(page.bounds, to: v) : v.bounds
        label.stringValue = s
        let h = label.intrinsicContentSize.height, w = min(label.wide + 1 + Island.Toast.pad * 2, Island.Toast.max, room.width - 40)
        label.frame = CGRect(x: Island.Toast.pad, y: 9, width: w - Island.Toast.pad * 2, height: h)
        let r = CGRect(x: (room.midX - w / 2).rounded(), y: v.bounds.height - Island.Toast.bottom - h - 18, width: w, height: h + 18)
        if new {
            frame = r
            v.addSubview(self)
            alphaValue = 0
            Motion.fade(Island.Motion.appear) { animator().alphaValue = 1 }
        } else {
            Motion.move { self.frame = r }
        }
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [.announcement: s, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
        ends?.invalidate()
        ends = Timer.scheduledTimer(withTimeInterval: 1.6 + Double(s.count) * 0.03, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                Motion.fade(Island.Motion.leave) { self?.animator().alphaValue = 0 } done: { if self?.alphaValue == 0 { self?.removeFromSuperview() } }
            }
        }
    }
}
