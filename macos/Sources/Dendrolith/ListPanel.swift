import AppKit
import Islands

/// The second panel: what has changed, and the message; or the history.
final class ListPanel: Area {
    private let id: UInt32
    private let grip = Grip(), title = Label(.rowStrong), detail = Label(.small, \.dim)
    let sideButton: BarButton, ownButton: BarButton, findButton: BarButton
    let field: Field
    private let notice: NoticeView
    let rows = Rows(takesKeys: true)
    private let empty = Label(.small, \.dim)
    let draft: DraftView
    private(set) var state: WindowState?
    private var stamp: UInt64 = .max, seen: UInt64 = .max
    private(set) var finding = false
    /// Where the bar's first button stands: the window's own may be there.
    var lead: CGFloat = Island.Button.edge { didSet { if lead != oldValue { needsLayout = true } } }

    // Rows that were asked for, and where they begin.
    private var files: [FileRow] = [], log: [LogRow] = [], from = 0
    private var lanes = 1
    private var isLog: Bool { state?.place == "history" || state?.place == "stash" }

    init(_ id: UInt32) {
        self.id = id
        sideButton = BarButton("sidebar.left", L("Sidebar")) { App.shared.send("view.sidebar", in: id) }
        ownButton = BarButton("line.3.horizontal.decrease", L("Show This Branch Only")) { App.shared.send("view.own", in: id) }
        findButton = BarButton("magnifyingglass", L("Find"))
        field = Field(L("Find"), icon: "magnifyingglass")
        notice = NoticeView(id)
        draft = DraftView(id)
        super.init()
        layer?.masksToBounds = true
        for v in [rows, empty, draft, notice, field, grip, title, detail, sideButton, ownButton, findButton] as [NSView] { addSubview(v) }
        findButton.press = { [weak self] in self?.find(nil) }
        empty.alignment = .center
        rows.inset = Island.Row.inset
        rows.bottom = Island.Row.inset
        rows.page.setAccessibilityIdentifier("list")
        field.input.setAccessibilityIdentifier("filter")
        field.changed = { [weak self] s in App.shared.send(self?.isLog == true ? "log.search" : "file.filter", s, in: id) }
        field.key = { [weak self] k in
            switch k {
            case "cancelOperation:": self?.find(false)
            case "moveDown:", "insertNewline:": self?.focus()
            default: return false
            }
            return true
        }
        rows.load = { [weak self] r in self?.load(r) }
        rows.name = { [weak self] i in self?.name(i) ?? "" }
        rows.mark = { [weak self] i in self?.mark(i) ?? 0 }
        rows.paint = { [weak self] i, r, c in self?.paint(i, r, c) }
        rows.isPicked = { [weak self] i in self.map { $0.isLog ? $0.commit(i)?.picked ?? false : $0.file(i)?.picked ?? false } ?? false }
        rows.press = { [weak self] i, p, e in self?.press(i, p, e) }
        rows.twice = { [weak self] i in self?.twice(i) }
        rows.menuFor = { [weak self] i in self?.menu(i) }
        rows.key = { [weak self] e in self?.key(e) ?? false }
        rows.tip = { [weak self] i in self.map { $0.isLog ? $0.commit(i)?.subject ?? "" : $0.file(i).map { $0.from.isEmpty ? $0.path : "\($0.from) → \($0.path)" } ?? "" } ?? "" }
        rows.says = { [weak self] i in self?.says(i) ?? ("", "") }
        rows.all = { [weak self] in if self?.isLog == false { App.shared.send("file.all", in: id) } }
        rows.copies = { [weak self] in App.shared.send(self?.isLog == true ? "log.copy" : "file.copy-path", in: id) }
    }
    required init?(coder: NSCoder) { fatalError() }

    // MARK: what is shown

    func show(_ s: WindowState, animated: Bool) {
        let old = state, other = old?.place != s.place || old?.title != s.title
        state = s
        let name = s.title, small = s.place != "changes" && !s.of.isEmpty ? s.of : s.detail
        title.say(name, fades: animated)
        detail.say(small, fades: animated)
        title.toolTip = s.title
        findButton.isOn = finding
        findButton.isEnabled = s.place != "stash"
        if s.place == "stash", finding { finding = false; needsLayout = true }
        field.hint = s.place == "history" ? L("Message, author or commit") : L("Name of a file")
        let text = s.place == "history" ? s.query : s.filter
        if !field.isEdited || text.isEmpty, field.text != text { field.text = text }
        if !text.isEmpty, !finding { finding = true }
        sideButton.toolTip = s.sidebar ? L("Hide Sidebar") : L("Show Sidebar")
        ownButton.isOn = s.own
        let own = s.own ? L("Show Merged Commits Too") : L("Show This Branch Only")
        if ownButton.toolTip != own { ownButton.toolTip = own; ownButton.setAccessibilityLabel(own) }
        rows.rowHeight = isLog ? Island.Row.tall : Island.Row.height
        rows.top = 0
        let moved = notice.show(s.notice) || old?.place != s.place || old?.canOwn != s.canOwn
        let grew = draft.show(s.draft, on: s.place == "changes" && s.id != 0, animated: animated)
        if stamp != s.listStamp || other {
            stamp = s.listStamp
            (files, log) = ([], [])
            if other || old?.straight != s.straight { lanes = 1 }
            if other { rows.toTop() }
            // Another list isn't the old one with rows that moved.
            rows.show(Int(s.listLen), animated: animated && !other)
            if animated, other { Motion.cross(rows.page.layer) }
        }
        empty.say(s.loading && s.listLen == 0 ? "" : s.empty, fades: animated)
        empty.isHidden = s.listLen > 0
        if seen != s.showStamp {
            seen = s.showStamp
            if s.showRow >= 0 { rows.reveal(Int(s.showRow)) }
        }
        if moved || grew { if animated { Motion.move { self.place() } } else { place() } } else { Motion.still { self.names() } }
    }

    func find(_ on: Bool?) {
        let new = (on ?? !finding) && findButton.isEnabled
        if new, finding { return field.focus() }
        finding = new
        findButton.isOn = new
        Motion.move { self.place() }
        if new { field.focus() } else {
            if !field.text.isEmpty { field.text = ""; field.changed("") }
            focus()
        }
    }
    func focus() { window?.makeFirstResponder(rows.page) }

    override func layout() { super.layout(); place() }
    private func names() {
        let by = Island.Window.barTop, x = lead + Island.Button.step + 4, end = bounds.width - Island.Button.edge - Island.Button.step * (state?.canOwn == true ? 2 : 1) - 4
        let th = title.intrinsicContentSize.height, tw = min(title.wide, max(end - x, 0))
        title.frame = CGRect(x: x, y: by + ((Island.Button.height - th) / 2).rounded(), width: tw, height: th)
        let dh = detail.intrinsicContentSize.height, dx = x + tw + 8
        detail.frame = CGRect(x: dx, y: by + ((Island.Button.height - dh) / 2).rounded(), width: max(end - dx, 0), height: dh)
        detail.isHidden = end - dx < 40
    }
    private func place() {
        let w = bounds.width, by = Island.Window.barTop
        guard w > 0 else { return }
        grip.frame = CGRect(x: 0, y: 0, width: w, height: Island.Window.bar)
        sideButton.frame = CGRect(x: lead, y: by, width: Island.Button.width, height: Island.Button.height)
        findButton.frame = CGRect(x: w - Island.Button.edge - Island.Button.width, y: by, width: Island.Button.width, height: Island.Button.height)
        ownButton.frame = findButton.frame.offsetBy(dx: -Island.Button.step, dy: 0)
        ownButton.alphaValue = state?.canOwn == true ? 1 : 0
        ownButton.isHidden = state?.canOwn != true
        names()
        var y = Island.Window.bar
        field.frame = CGRect(x: Island.Find.inset, y: y, width: w - Island.Find.inset * 2, height: Island.Button.height)
        field.alphaValue = finding ? 1 : 0
        field.isHidden = !finding
        if finding { y += Island.Find.bar - 4 }
        let n = notice.height(w)
        notice.frame = CGRect(x: 0, y: y, width: w, height: n)
        y += n
        let on = state?.place == "changes", d = draft.height(w)
        draft.frame = CGRect(x: 0, y: on ? bounds.height - d : bounds.height, width: w, height: d)
        draft.alphaValue = on ? 1 : 0
        draft.isHidden = !on
        rows.frame = CGRect(x: 0, y: y, width: w, height: max(bounds.height - y - (on ? d : 0), 0))
        let eh = empty.intrinsicContentSize.height
        empty.frame = CGRect(x: Island.Row.text, y: rows.frame.midY - eh, width: w - Island.Row.text * 2, height: eh)
    }

    // MARK: rows

    private func load(_ r: Range<Int>) {
        let have = isLog ? log.count : files.count
        if r.lowerBound >= from, r.upperBound <= from + have, have > 0 { return }
        // Some more on both sides, so that scrolling asks seldom.
        let a = max(r.lowerBound - 40, 0), b = r.upperBound + 60
        from = a
        if isLog {
            log = App.shared.core.log(id: id, from: UInt32(a), to: UInt32(b))
            let most = log.lazy.flatMap(\.segs).map { Int($0.lane) + 1 }.max() ?? (log.contains { $0.lane > 0 } ? 2 : 1)
            lanes = max(lanes, min(most, ListPanel.mostLanes))
        } else {
            files = App.shared.core.files(id: id, from: UInt32(a), to: UInt32(b))
        }
    }
    private static let mostLanes = 6, lane: CGFloat = 12

    func file(_ i: Int) -> FileRow? { i >= from && i - from < files.count ? files[i - from] : nil }
    func commit(_ i: Int) -> LogRow? { i >= from && i - from < log.count ? log[i - from] : nil }
    private func name(_ i: Int) -> String { isLog ? commit(i)?.oid ?? "" : file(i).map { "\($0.repo) \($0.path)" } ?? "" }
    /// The text of a commit begins after the lines, so their number counts.
    private func mark(_ i: Int) -> Int { isLog ? (commit(i)?.hashValue ?? 0) &+ lanes : file(i)?.hashValue ?? 0 }

    private func says(_ i: Int) -> (String, String) {
        if isLog { return commit(i).map { ($0.subject, "\($0.author), \(Look.now.time($0.time))") } ?? ("", "") }
        return file(i).map { ($0.head ? $0.name : $0.path, $0.check == 1 ? L("Staged") : $0.check == 2 ? L("Staged in part") : L("Not staged")) } ?? ("", "")
    }

    private func paint(_ i: Int, _ r: CGRect, _ c: CGContext) {
        if isLog { if let x = commit(i) { paint(x, r, c) } } else if let x = file(i) { paint(x, r, c) }
    }

    private static let box = Island.Page.check
    private var boxAt: CGFloat { Island.Row.text }

    private func paint(_ f: FileRow, _ r: CGRect, _ c: CGContext) {
        let p = Look.now.paint, b = CGRect(x: boxAt, y: (r.height - Self.box) / 2, width: Self.box, height: Self.box)
        c.setAlpha(f.without ? 0.35 : 1)
        Pen.check(f.check, b, in: c)
        c.setAlpha(1)
        var x = b.maxX + 8, end = r.width - Island.Row.inset - Island.Row.count
        if f.head {
            Pen.round(CGRect(x: x, y: r.height / 2 - 4, width: 8, height: 8), 4, p.hasFacets ? p.facet(Int(f.color)) : p.accent, in: c)
            x += 14
            end -= Pen.write(Int(f.count).formatted(), .number, p.dim, x: end, y: 0, height: r.height, width: 60, right: true, in: c) + 8
            let w = Pen.write(f.name, .rowStrong, p.text, x: x, y: 0, height: r.height, width: end - x, in: c)
            let more = f.without ? L("left out") : f.dir
            if end - x - w > 30 { Pen.write(more, .small, p.dim, x: x + w + 8, y: 0, height: r.height, width: end - x - w - 8, in: c) }
            return
        }
        let ink = switch f.letter { case "N", "A": p.addedInk; case "D", "U": p.error; default: p.dim }
        Pen.write(f.letter, .number, ink, x: end, y: 0, height: r.height, width: 14, right: true, in: c)
        end -= 18
        if f.sub {
            Pen.icon("shippingbox", Island.Icon.row, p.dim, mid: CGPoint(x: x + 7, y: r.height / 2), in: c)
            x += 20
        }
        let w = Pen.write(f.name, .row, f.letter == "D" ? p.dim : p.text, x: x, y: 0, height: r.height, width: end - x, in: c)
        if end - x - w > 24, !f.dir.isEmpty { Pen.write(f.dir, .small, p.dim, x: x + w + 8, y: 0, height: r.height, width: end - x - w - 8, middle: true, in: c) }
    }

    private func paint(_ g: LogRow, _ r: CGRect, _ c: CGContext) {
        let p = Look.now.paint, L = Self.lane, first = Island.Row.firstTop + Island.Row.firstHeight / 2
        func at(_ lane: UInt8) -> CGFloat { Island.Row.text + CGFloat(min(Int(lane), Self.mostLanes)) * L + 1 }
        var x = Island.Row.text
        if !g.segs.isEmpty || g.lane > 0 || g.color > 0 {
            c.setLineWidth(Island.Stroke.check)
            c.setLineCap(.butt)
            for s in g.segs where Int(s.lane) < Self.mostLanes {
                c.setStrokeColor(p.facet(Int(s.color)))
                let a = at(s.lane), b = at(g.lane)
                switch s.way {
                case 0: c.move(to: CGPoint(x: a, y: 0)); c.addLine(to: CGPoint(x: a, y: r.height))
                case 1:
                    c.move(to: CGPoint(x: a, y: 0))
                    if a == b { c.addLine(to: CGPoint(x: b, y: first)) } else { c.addCurve(to: CGPoint(x: b, y: first), control1: CGPoint(x: a, y: first * 0.7), control2: CGPoint(x: b, y: first * 0.3)) }
                default:
                    c.move(to: CGPoint(x: b, y: first))
                    let h = r.height - first
                    if a == b { c.addLine(to: CGPoint(x: a, y: r.height)) } else { c.addCurve(to: CGPoint(x: a, y: r.height), control1: CGPoint(x: b, y: first + h * 0.6), control2: CGPoint(x: a, y: first + h * 0.4)) }
                }
                c.strokePath()
            }
            if Int(g.lane) < Self.mostLanes {
                let o = CGPoint(x: at(g.lane), y: first), s: CGFloat = g.merge ? 3 : 4, color = p.facet(Int(g.color))
                Pen.round(CGRect(x: o.x - s - 2, y: o.y - s - 2, width: s * 2 + 4, height: s * 2 + 4), s + 2, p.host, in: c)
                Pen.round(CGRect(x: o.x - s, y: o.y - s, width: s * 2, height: s * 2), s, color, in: c)
                // Not at a remote yet: a ring.
                if g.fresh { Pen.round(CGRect(x: o.x - s + 1.5, y: o.y - s + 1.5, width: s * 2 - 3, height: s * 2 - 3), s, p.host, in: c) }
            }
            x += CGFloat(lanes) * L + 2
        }
        let end = r.width - Island.Row.text, y1 = Island.Row.firstTop, h1 = Island.Row.firstHeight, y2 = Island.Row.secondTop, h2 = Island.Row.secondHeight
        let w = Pen.write(Look.now.time(g.time), .small, p.dim, x: end, y: y1, height: h1, width: 110, right: true, in: c)
        Pen.write(g.subject, g.head ? .rowStrong : g.merge ? .row : .rowStrong, g.merge && !g.head ? p.dim : p.text, x: x, y: y1, height: h1, width: end - x - w - 10, in: c)
        var x2 = x
        if !g.repo.isEmpty {
            Pen.round(CGRect(x: x2, y: y2 + h2 / 2 - 3.5, width: 7, height: 7), 3.5, p.facet(Int(g.repoColor)), in: c)
            x2 += 12
            x2 += Pen.write(g.repo, .small, p.dim, x: x2, y: y2, height: h2, width: 90, in: c) + 8
        }
        for h in g.chips.prefix(4) { x2 = chipOf(h, x: x2, y: y2, height: h2 - 1, most: min(end - x2 - 40, 130), c) }
        if !g.chips.isEmpty { x2 += 3 }
        Pen.write(g.author, .small, p.dim, x: x2, y: y2, height: h2, width: end - x2, in: c)
    }

    // MARK: doing

    private func arg(_ f: FileRow) -> String { "\(f.repo) \(f.path)" }

    private func press(_ i: Int, _ p: CGPoint, _ e: NSEvent?) {
        let m = e?.modifierFlags ?? [], how = m.contains(.shift) ? "extend" : m.contains(.command) ? "add" : ""
        if isLog { return App.shared.send("log.select", how.isEmpty ? String(i) : "\(i) \(how)", in: id) }
        guard let f = file(i) else { return }
        let onBox = p.x < boxAt + Self.box + 6
        if f.head { return App.shared.send(onBox ? "file.check-repo" : "file.repo", String(f.repo), in: id) }
        if onBox { return App.shared.send("file.check", arg(f), in: id) }
        App.shared.send(how == "extend" ? "file.extend" : how == "add" ? "file.add" : "file.pick", arg(f), in: id)
        App.shared.window(id)?.deeper(true)
    }
    private func twice(_ i: Int) {
        if isLog { return }
        guard let f = file(i) else { return }
        if f.head { App.shared.send("go.repo", String(f.repo), in: id) } else { App.shared.send("file.open-file", arg(f), in: id) }
    }
    private func menu(_ i: Int?) -> NSMenu? {
        guard let i else { return nil }
        if isLog {
            if commit(i)?.picked != true { App.shared.send("log.select", "\(i) keep", in: id) }
            return Menus.shared.context("commit", "", window: id)
        }
        guard let f = file(i) else { return nil }
        if f.head { return Menus.shared.context("files", String(f.repo), window: id) }
        App.shared.send("file.menu", arg(f), in: id)
        return Menus.shared.context("file", "", window: id)
    }
    private func key(_ e: NSEvent) -> Bool {
        let more = e.modifierFlags.contains(.shift) ? " extend" : "", app = App.shared, step = isLog ? "log.step" : "file.step"
        switch e.keyCode {
        case 125: app.send(step, "1" + more, in: id)
        case 126: app.send(step, "-1" + more, in: id)
        case 121: app.send(step, String(max(rows.visible.count - 1, 1)) + more, in: id)
        case 116: app.send(step, String(-max(rows.visible.count - 1, 1)) + more, in: id)
        case 115: app.send(step, "-1000000000" + more, in: id)
        case 119: app.send(step, "1000000000" + more, in: id)
        case 49 where !isLog: app.send("file.toggle", in: id)
        case 49: app.window(id)?.content.page.pageDown()
        case 36 where !isLog, 76 where !isLog: draft.focus()
        case 36, 76: app.window(id)?.deeper(true); app.window(id)?.content.page.focus()
        case 48: app.window(id)?.tab(back: e.modifierFlags.contains(.shift))
        case 53: if finding { find(false) } else { return false }
        case 124: app.window(id)?.deeper(true); app.window(id)?.content.page.focus()
        case 123: app.window(id)?.focusSide()
        default: return false
        }
        return true
    }
}

/// A name of a branch, a tag or a remote's branch.
@MainActor func chipOf(_ h: ChipView, x: CGFloat, y: CGFloat, height: CGFloat, most: CGFloat, _ c: CGContext) -> CGFloat {
    let p = Look.now.paint
    let icon = switch h.kind { case "tag": "tag"; case "remote": "cloud"; case "stash": "tray"; default: "" }
    return Pen.chip(h.name, icon: icon, strong: h.kind == "head", x: x, y: y, height: height, most: most, ground: h.kind == "head" ? p.picked : p.row, in: c)
}

/// Something about the place that one should know, and what can be done.
final class NoticeView: Area {
    private let id: UInt32
    private let icon = NSImageView(), title = Label(.rowStrong), detail = Label(.small, \.dim)
    private var buttons: [WordButton] = []
    private(set) var state = Notice(kind: "", title: "", detail: "", buttons: [])

    init(_ id: UInt32) {
        self.id = id
        super.init()
        layer?.masksToBounds = true
        icon.symbolConfiguration = .init(pointSize: Island.Icon.bar, weight: .regular)
        icon.imageScaling = .scaleNone
        for v in [icon, title, detail] as [NSView] { addSubview(v) }
        detail.maximumNumberOfLines = 3
        detail.lineBreakMode = .byWordWrapping
        detail.cell?.wraps = true
    }
    required init?(coder: NSCoder) { fatalError() }

    /// True when it takes another room.
    func show(_ n: Notice) -> Bool {
        guard n != state else { return false }
        let old = state
        state = n
        if n.kind.isEmpty { return true }
        title.say(n.title)
        title.toolTip = n.title
        detail.say(n.detail)
        icon.image = NSImage(systemSymbolName: n.kind == "conflict" ? "exclamationmark.triangle" : n.kind == "pin" ? "pin" : n.kind == "loose" ? "point.topleft.down.to.point.bottomright.curvepath" : "clock.arrow.circlepath", accessibilityDescription: nil)
        if old.buttons != n.buttons {
            buttons.forEach { $0.removeFromSuperview() }
            buttons = n.buttons.map { b in WordButton(b.title) { [id] in App.shared.send(b.id, b.arg, in: id) } }
            buttons.forEach(addSubview)
        }
        repaint()
        needsLayout = true
        return true
    }
    override func repaint() {
        super.repaint()
        icon.contentTintColor = state.kind == "conflict" ? Look.now.color(\.error) : Look.now.color(\.dim)
    }

    private func lines(_ w: CGFloat) -> CGFloat {
        let s = NSAttributedString(string: state.detail, attributes: [.font: Island.Text.small.native])
        let one = ceil(s.size().height)
        return min(ceil(s.boundingRect(with: CGSize(width: w - Island.Row.text * 2 - 24, height: 1000), options: .usesLineFragmentOrigin).height), one * 3)
    }
    /// The buttons go on in a second row when they don't fit in one.
    private func deck(_ w: CGFloat, _ put: (WordButton, CGPoint) -> Void) -> CGFloat {
        var x = Island.Row.text + 24 - 8, y: CGFloat = 0
        for b in buttons {
            if x + b.frame.width > w - 6, x > Island.Row.text + 24 { x = Island.Row.text + 24 - 8; y += Island.Button.height }
            put(b, CGPoint(x: x, y: y))
            x += b.frame.width
        }
        return buttons.isEmpty ? 0 : y + Island.Button.height
    }
    func height(_ w: CGFloat) -> CGFloat {
        guard !state.kind.isEmpty, w > 0 else { return 0 }
        return Island.Row.firstTop + Island.Row.firstHeight + lines(w) + 4 + deck(w) { _, _ in } + Island.Row.inset
    }
    override func layout() {
        super.layout()
        let w = bounds.width, x = Island.Row.text + 24, y = Island.Row.firstTop
        icon.frame = CGRect(x: Island.Row.text - 2, y: y, width: 18, height: Island.Row.firstHeight)
        title.frame = CGRect(x: x, y: y, width: w - x - Island.Row.text, height: Island.Row.firstHeight)
        let h = lines(w)
        detail.frame = CGRect(x: x, y: y + Island.Row.firstHeight, width: w - x - Island.Row.text, height: h)
        _ = deck(w) { b, p in b.setFrameOrigin(CGPoint(x: p.x, y: y + Island.Row.firstHeight + h + 4 + p.y)) }
    }
}
