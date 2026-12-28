import AppKit
import Islands

/// What has changed, line by line. Only rows on the screen are asked for.
final class PageView: Area {
    private let id: UInt32
    let scroll = NSScrollView(), sheet = Sheet()
    let head: HeadView
    private let over = RowLayer(), shade = Quiet()
    private let empty = Label(.small, \.dim)
    private(set) var state: PageState?
    private var headHeight: CGFloat = 0

    private var rows: [RowView] = [], first = 0
    private var layers: [Int: RowLayer] = [:], spare: [RowLayer] = []
    private var strip: RowView?, stripRow = 0, until: CGFloat = 0
    private var span: (CGFloat, CGFloat) = (0, -1), drawn: (CGFloat, CGFloat) = (0, 0)

    /// The row under the pointer, the place it is in, and the word to press.
    private var hot: Int? , hotPlace: Int?, hotZone: String?
    private var anchor: Int?, last: Int?

    private static let font = Island.Text.code.native as CTFont
    static let letter = NSAttributedString(string: "0", attributes: [.font: Island.Text.code.native]).size().width
    private static let digit = NSAttributedString(string: "0", attributes: [.font: Island.Text.number.native]).size().width
    private static let side = Island.Page.blockX

    /// What is seen of the page. The size is the own one: inside a move the
    /// scroll view's is still on its way.
    private var seen: CGRect { CGRect(origin: scroll.contentView.bounds.origin, size: bounds.size) }

    final class Sheet: NSView {
        weak var owner: PageView?
        override var isFlipped: Bool { true }
        override var wantsUpdateLayer: Bool { true }
        override func updateLayer() {}
        override var acceptsFirstResponder: Bool { true }
        override func keyDown(with e: NSEvent) { if owner?.key(e) != true { super.keyDown(with: e) } }
        override func mouseDown(with e: NSEvent) { window?.makeFirstResponder(self); owner?.down(e) }
        override func mouseDragged(with e: NSEvent) { owner?.dragged(e) }
        override func mouseUp(with e: NSEvent) { owner?.anchor = nil }
        override func mouseMoved(with e: NSEvent) { owner?.point(convert(e.locationInWindow, from: nil)) }
        override func mouseEntered(with e: NSEvent) { owner?.point(convert(e.locationInWindow, from: nil)) }
        override func mouseExited(with e: NSEvent) { owner?.point(nil) }
        override func menu(for e: NSEvent) -> NSMenu? { owner?.menu(convert(e.locationInWindow, from: nil)) }
        override func accessibilityChildren() -> [Any]? { owner?.parts() }
        @objc func copy(_ s: Any?) { if let owner { App.shared.send("page.copy", in: owner.id) } }
        override func selectAll(_ s: Any?) { if let owner { App.shared.send("page.all", in: owner.id) } }
        override func cancelOperation(_ s: Any?) { if let owner { App.shared.send("page.none", in: owner.id) } }
    }

    init(_ id: UInt32) {
        self.id = id
        head = HeadView(id)
        super.init()
        sheet.owner = self
        sheet.wantsLayer = true
        sheet.layerContentsRedrawPolicy = .never
        sheet.setAccessibilityElement(true)
        sheet.setAccessibilityRole(.list)
        sheet.setAccessibilityIdentifier("page")
        sheet.setAccessibilityLabel(L("Changes"))
        scroll.documentView = sheet
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.automaticallyAdjustsContentInsets = false
        scroll.usesPredominantAxisScrolling = true
        addSubview(scroll)
        sheet.addSubview(head)
        shade.zPosition = -1
        shade.opacity = 0
        sheet.layer?.addSublayer(shade)
        over.zPosition = 5
        over.isHidden = true
        over.paint = { [weak self] r, c in self?.paintStrip(r, c) }
        sheet.layer?.addSublayer(over)
        empty.alignment = .center
        addSubview(empty)
        sheet.addTrackingArea(NSTrackingArea(rect: .zero, options: [.inVisibleRect, .mouseEnteredAndExited, .mouseMoved, .activeInKeyWindow], owner: sheet))
        scroll.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification, object: scroll.contentView)
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }

    override func repaint() {
        super.repaint()
        shade.backgroundColor = Look.now.paint.selection
        for (_, l) in layers { l.setNeedsDisplay() }
        over.setNeedsDisplay()
    }

    // MARK: what is shown

    func show(_ s: PageState, animated: Bool) {
        let old = state
        state = s
        empty.say(s.error, fades: animated)
        empty.isHidden = s.error.isEmpty
        guard old?.stamp != s.stamp || old?.there != s.there else { return }
        let another = old?.token != s.token
        head.show(s.head)
        span = (0, -1)
        size()
        if another {
            scroll.contentView.scroll(to: .zero)
            scroll.reflectScrolledClipView(scroll.contentView)
            if animated { Motion.cross(sheet.layer) }
        }
        fill(again: true, animated: animated && !another && old?.rows != s.rows)
    }

    override func layout() {
        super.layout()
        scroll.frame = bounds
        let h = empty.intrinsicContentSize.height
        empty.frame = CGRect(x: Island.Page.side, y: (bounds.height / 2 - h).rounded(), width: max(bounds.width - Island.Page.side * 2, 0), height: h)
        size()
        fill(again: true, animated: false)
    }
    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        for l in layers.values + spare + [over] { l.contentsScale = window?.backingScaleFactor ?? 2; l.setNeedsDisplay() }
    }

    private var isBlame: Bool { state?.head.kind == "blame" }
    private var authors: CGFloat { isBlame ? Island.Window.sidebarMin + 20 : 0 }
    /// Where the text begins.
    private var gutter: CGFloat {
        let one = CGFloat(max(state?.digits ?? 1, 2)) * Self.digit
        return Self.side + authors + (isBlame ? one : one * 2 + 10) + 22
    }

    private func size() {
        guard let s = state else { return }
        let v = bounds.size, w = max(v.width, gutter + CGFloat(s.widest) * Self.letter + 40)
        headHeight = s.head.kind.isEmpty ? 0 : head.height(v.width)
        head.isHidden = s.head.kind.isEmpty
        let h = headHeight + (s.there ? CGFloat(s.height) : 0)
        let new = CGSize(width: w, height: max(h + (h > v.height ? Island.Page.bottom : 0), v.height))
        if sheet.frame.size != new { sheet.setFrameSize(new) }
        head.frame = CGRect(x: seen.minX, y: 0, width: v.width, height: headHeight)
    }

    @objc private func scrolled() {
        let b = seen
        if head.frame.minX != b.minX { head.setFrameOrigin(CGPoint(x: b.minX, y: 0)) }
        fill(again: b.minX != drawn.0, animated: false)
        if hot != nil, let w = window { point(sheet.convert(w.mouseLocationOutsideOfEventStream, from: nil)) }
    }

    private func fill(again: Bool, animated: Bool) {
        guard let s = state, s.there, s.rows > 0 else {
            for (_, l) in layers { l.isHidden = true; spare.append(l) }
            layers = [:]
            rows = []
            over.isHidden = true
            shade.opacity = 0
            return
        }
        let b = seen, a = b.minY - headHeight, z = b.maxY - headHeight
        if a < span.0 || z > span.1 {
            // More than is seen, so that scrolling asks seldom.
            let from = max(a - b.height / 2, 0), to = z + b.height / 2
            let p = App.shared.core.page(id: id, from: Double(from), to: Double(to))
            (rows, first) = (p.rows, Int(p.first))
            span = (from == 0 ? -.infinity : from, CGFloat(p.rows.last.map { $0.top + Double($0.height) } ?? 0) >= CGFloat(s.height) ? .infinity : to)
        }
        drawn = (b.minX, b.width)
        let scale = window?.backingScaleFactor ?? 2
        var new: [Int: RowLayer] = [:]
        for (k, r) in rows.enumerated() where CGFloat(r.top) < z && CGFloat(r.top) + CGFloat(r.height) > a {
            let i = first + k, old = layers.removeValue(forKey: i), l = old ?? spare.popLast() ?? RowLayer()
            if l.superlayer == nil { sheet.layer?.addSublayer(l) }
            l.isHidden = false
            l.opacity = 1
            if l.contentsScale != scale { l.contentsScale = scale }
            let f = CGRect(x: b.minX, y: headHeight + CGFloat(r.top), width: b.width, height: CGFloat(r.height))
            let was = l.frame
            if was != f { l.frame = f }
            let m = r.hashValue
            if again || old == nil || l.mark != m {
                l.mark = m
                l.paint = { [weak self] rect, c in self?.paint(r, i, rect, c) }
                l.setNeedsDisplay()
            }
            if animated { if old == nil { Motion.appear(l) } else if was.minY != f.minY { Motion.slide(l, "position.y", from: was.minY - f.minY, spring: true, Island.Motion.move) } }
            new[i] = l
        }
        for (_, l) in layers { l.isHidden = true; l.paint = nil; l.mark = 0; l.removeAllAnimations(); spare.append(l) }
        layers = new
        chosen()
        stick(a, b, again, scale)
    }

    /// The strip of a file stays while its lines are seen.
    private func stick(_ a: CGFloat, _ b: CGRect, _ again: Bool, _ scale: CGFloat) {
        guard a > 0, !isBlame, let i = rows.firstIndex(where: { CGFloat($0.top) + CGFloat($0.height) > a }) else { over.isHidden = true; strip = nil; return }
        let row = first + i
        if strip == nil || row < stripRow || a >= until || again {
            let p = App.shared.core.page(id: id, from: Double(a), to: Double(a))
            guard let o = p.over else { over.isHidden = true; strip = nil; return }
            if strip != o || stripRow != Int(p.overRow) || again { over.setNeedsDisplay() }
            (strip, stripRow, until) = (o, Int(p.overRow), CGFloat(p.until))
        }
        // The gap after it isn't its own.
        let h = Island.Page.strip, y = min(a, until - h - Island.Page.between)
        over.isHidden = CGFloat(strip!.top) >= a || y + h < a
        if over.contentsScale != scale { over.contentsScale = scale; over.setNeedsDisplay() }
        let f = CGRect(x: b.minX, y: headHeight + y, width: b.width, height: h)
        if over.frame.size != f.size { over.setNeedsDisplay() }
        over.frame = f
    }

    private func chosen() {
        guard let s = state, s.to > s.from, let a = top(Int(s.from)), let z = top(Int(s.to)) else { shade.opacity = 0; return }
        let b = seen
        shade.opacity = 1
        shade.frame = CGRect(x: b.minX, y: headHeight + a, width: b.width, height: z - a)
    }
    private func top(_ row: Int) -> CGFloat? {
        if row >= first, row - first < rows.count { return CGFloat(rows[row - first].top) }
        return CGFloat(App.shared.core.pageTop(id: id, row: UInt32(row)))
    }

    // MARK: drawing

    struct Zone { var id: String, arg: String, title: String, rect: CGRect }

    /// Words to press in a row, from its right edge.
    private func zones(_ r: RowView, _ i: Int, _ width: CGFloat) -> [Zone] {
        guard let s = state else { return [] }
        var all: [(String, String, String)] = []
        let some = s.to > s.from && place(of: Int(s.from)) == i
        switch r.kind {
        case "file" where s.local && r.open || r.kind == "file" && s.local:
            all = [(r.staged ? "page.unstage" : "page.stage", String(i), L(r.staged ? "Unstage" : "Stage")), ("page.discard", String(i), L("Discard"))]
        case "place" where s.local:
            all = [(r.staged ? "page.unstage" : "page.stage", String(i), L(r.staged ? (some ? "Unstage Lines" : "Unstage") : (some ? "Stage Lines" : "Stage"))), ("page.discard", String(i), L(some ? "Discard Lines" : "Discard"))]
        case "clash-head":
            all = [("page.take", "\(i) ours", L("Ours")), ("page.take", "\(i) theirs", L("Theirs")), ("page.take", "\(i) both", L("Both"))]
        case "note" where r.sign == "submodule": all = [("page.sub", String(i), L("Show Its Commits"))]
        case "note" where r.sign == "long": all = [("page.fold", String(stripOf(i)), L("Show"))]
        default: return []
        }
        var x = width - Self.side, out: [Zone] = []
        for (id, arg, t) in all.reversed() {
            let w = ceil(NSAttributedString(string: t, attributes: [.font: Island.Text.small.native]).size().width) + 16
            x -= w
            out.insert(Zone(id: id, arg: arg, title: t, rect: CGRect(x: x + 8, y: 0, width: w, height: CGFloat(r.height))), at: 0)
        }
        return out
    }
    /// For tests: what can be pressed in a row.
    func words(_ i: Int) -> [Zone] { view(i).map { zones($0, i, seen.width) } ?? [] }
    private func stripOf(_ i: Int) -> Int { (0...i).reversed().first { $0 >= first && $0 - first < rows.count && rows[$0 - first].kind == "file" } ?? stripRow }
    /// The strip of the place a row is in.
    private func place(of i: Int) -> Int? {
        var k = i
        while k >= first, k - first < rows.count {
            let kind = rows[k - first].kind
            if kind == "place" { return k }
            if kind != "line" { return nil }
            k -= 1
        }
        return nil
    }
    private func shows(_ r: RowView, _ i: Int) -> Bool {
        if r.kind == "clash-head" || r.kind == "note" { return true }
        if r.kind == "file" { return hot == i }
        guard let s = state else { return false }
        return hotPlace == i || (s.to > s.from && place(of: Int(s.from)) == i)
    }

    private func write(_ all: [Zone], _ r: CGRect, _ c: CGContext) {
        let p = Look.now.paint
        for z in all {
            if hotZone == z.id + z.arg { Pen.round(CGRect(x: z.rect.minX, y: (r.height - Island.Base.pill) / 2, width: z.rect.width, height: Island.Base.pill), Island.Radius.control, p.row, in: c) }
            Pen.write(z.title, .small, p.accent, x: z.rect.minX + 8, y: 0, height: r.height, width: z.rect.width, in: c)
        }
    }

    private func paintStrip(_ r: CGRect, _ c: CGContext) {
        guard let strip else { return }
        c.setFillColor(Look.now.paint.host)
        c.fill(r)
        paint(strip, stripRow, r, c)
    }

    private func paint(_ v: RowView, _ i: Int, _ r: CGRect, _ c: CGContext) {
        let p = Look.now.paint, x0 = seen.minX
        let words = shows(v, i) ? zones(v, i, r.width) : [], end = words.first.map { $0.rect.minX } ?? r.width - Self.side
        switch v.kind {
        case "file":
            c.setFillColor(p.fill)
            c.fill(r)
            Pen.icon(v.open ? "chevron.down" : "chevron.right", Island.Icon.small, p.dim, weight: .semibold, mid: CGPoint(x: Self.side + 4, y: r.midY), in: c)
            var x = Self.side + 18, e = end - 6
            if words.isEmpty {
                if v.gone > 0 { e -= Pen.write("−\(v.gone.formatted())", .number, p.error, x: e, y: 0, height: r.height, width: 80, right: true, in: c) + 8 }
                if v.added > 0 { e -= Pen.write("+\(v.added.formatted())", .number, p.addedInk, x: e, y: 0, height: r.height, width: 80, right: true, in: c) + 8 }
                if v.staged { e -= Pen.write(L("Staged"), .small, p.dim, x: e, y: 0, height: r.height, width: 120, right: true, in: c) + 8 }
            }
            x += Pen.write(v.text, .rowStrong, p.text, x: x, y: 0, height: r.height, width: e - x, in: c) + 8
            if e - x > 30 { Pen.write(v.detail, .small, p.dim, x: x, y: 0, height: r.height, width: e - x, middle: true, in: c) }
        case "place":
            let t = v.new == v.old ? L("Line {}", String(v.new)) : L("Lines {}–{}", String(v.new), String(v.old))
            let x = gutter - x0 * 0
            let w = Pen.write(t, .small, p.dim, x: x, y: 0, height: r.height, width: end - x, in: c)
            if end - x - w > 40 { Pen.write(v.text, .small, p.faint, x: x + w + 10, y: 0, height: r.height, width: end - x - w - 16, in: c) }
        case "note":
            let t = switch v.sign {
            case "binary": L("Not a text")
            case "long": L("Long: {} letters", v.detail)
            case "renamed": L("Renamed from {}", v.detail)
            case "copied": L("Copied from {}", v.detail)
            case "mode": L("Mode {}", v.detail)
            case "submodule": L("Submodule {}", v.detail)
            default: L("An empty file")
            }
            Pen.write(t, .small, p.dim, x: Self.side + 18, y: 0, height: r.height, width: end - Self.side - 24, in: c)
        case "clash-head":
            let x = gutter
            Pen.write(L("Conflict {}", String(v.new)), .rowStrong, p.error, x: Self.side + 18, y: 0, height: r.height, width: x + 60, in: c)
        case "line", "clash", "by": line(v, r, x0, c)
        default: break
        }
        write(words, r, c)
    }

    private func line(_ v: RowView, _ r: CGRect, _ x0: CGFloat, _ c: CGContext) {
        let p = Look.now.paint
        if v.sign == "m" {
            c.setFillColor(p.line)
            c.fill(CGRect(x: gutter, y: r.midY.rounded(), width: r.width - gutter - Self.side, height: Island.Stroke.line))
            return
        }
        let ground: CGColor? = switch v.sign { case "+": p.added; case "-": p.gone; case "o": p.ours; case "t": p.theirs; case "b": p.fill; default: nil }
        if let ground { c.setFillColor(ground); c.fill(r) }
        let x = gutter - x0
        // What scrolls doesn't go over the numbers.
        c.saveGState()
        c.clip(to: CGRect(x: gutter - 4, y: 0, width: max(r.width - gutter + 4, 0), height: r.height))
        if !v.text.isEmpty {
            let s = NSMutableAttributedString(string: v.text, attributes: [.init(kCTFontAttributeName as String): Self.font, .init(kCTForegroundColorAttributeName as String): p.text])
            let n = s.length
            for q in v.spans where Int(q.end) <= n && Int(q.kind) < p.kinds.count && q.kind > 0 {
                s.addAttribute(.init(kCTForegroundColorAttributeName as String), value: p.kinds[Int(q.kind)], range: NSRange(location: Int(q.start), length: Int(q.end - q.start)))
            }
            let l = CTLineCreateWithAttributedString(s)
            for q in v.words where Int(q.end) <= n {
                let a = CTLineGetOffsetForStringIndex(l, Int(q.start), nil), b = CTLineGetOffsetForStringIndex(l, Int(q.end), nil)
                Pen.round(CGRect(x: x + a - 1, y: 1.5, width: b - a + 2, height: r.height - 3), Island.Radius.mark - 1, v.sign == "+" ? p.addedWord : p.goneWord, in: c)
            }
            c.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
            c.textPosition = CGPoint(x: x, y: ((r.height - CTFontGetAscent(Self.font) - CTFontGetDescent(Self.font)) / 2 + CTFontGetAscent(Self.font)).rounded())
            CTLineDraw(l, c)
        }
        c.restoreGState()
        if v.sign == "\\" { Pen.write(L("No line end at the end of the file"), .small, p.dim, x: gutter, y: 0, height: r.height, width: r.width - gutter, in: c) }
        let one = CGFloat(max(state?.digits ?? 1, 2)) * Self.digit
        func number(_ n: UInt32, _ right: CGFloat) { if n > 0 { Pen.write(String(n), .number, p.faint, x: right, y: 0, height: r.height, width: one + 4, right: true, in: c) } }
        if isBlame {
            if v.first {
                let e = Self.side + authors - 14, w = Pen.write(Look.now.time(v.time), .small, p.dim, x: e, y: 0, height: r.height, width: 80, right: true, in: c)
                Pen.write(v.detail, .small, p.text, x: Self.side, y: 0, height: r.height, width: e - w - Self.side - 8, in: c)
                c.setFillColor(p.line)
                c.fill(CGRect(x: 0, y: 0, width: r.width, height: Island.Stroke.hairline))
            }
            number(v.new, Self.side + authors + one)
        } else if v.kind == "clash" {
            number(v.new, Self.side + one * 2 + 10)
        } else {
            number(v.old, Self.side + one)
            number(v.new, Self.side + one * 2 + 10)
            if v.sign == "+" || v.sign == "-" { Pen.write(v.sign == "+" ? "+" : "−", .number, v.sign == "+" ? p.addedInk : p.error, x: gutter - 14, y: 0, height: r.height, width: 12, in: c) }
        }
    }

    // MARK: the pointer

    private func row(at y: CGFloat) -> Int? {
        let y = Double(y - headHeight)
        guard y >= 0, let k = rows.firstIndex(where: { $0.top <= y && $0.top + Double($0.height) > y }) else { return nil }
        return first + k
    }
    private func view(_ i: Int) -> RowView? { i >= first && i - first < rows.count ? rows[i - first] : i == stripRow ? strip : nil }

    /// The row, or the strip that lies over it, and the place in it.
    private func hit(_ p: CGPoint) -> (Int, RowView, CGPoint)? {
        let x = p.x - seen.minX
        if !over.isHidden, over.frame.contains(p), let strip { return (stripRow, strip, CGPoint(x: x, y: p.y - over.frame.minY)) }
        guard let i = row(at: p.y), let v = view(i) else { return nil }
        return (i, v, CGPoint(x: x, y: p.y - headHeight - CGFloat(v.top)))
    }

    private func point(_ p: CGPoint?) {
        let h = p.flatMap(hit), new = h?.0, place = new.flatMap(place(of:))
        let zone = h.flatMap { i, v, q in shows(v, i) || new == i ? zones(v, i, seen.width).first { $0.rect.contains(q) }.map { $0.id + $0.arg } : nil }
        guard new != hot || place != hotPlace || zone != hotZone else { return }
        let before = [hot, hotPlace].compactMap { $0 }
        (hot, hotPlace, hotZone) = (new, place, zone)
        for i in Set(before + [new, place].compactMap { $0 }) {
            guard let v = view(i), ["file", "place", "clash-head", "note"].contains(v.kind) else { continue }
            if let l = layers[i] { Motion.cross(l, Island.Motion.shade); l.setNeedsDisplay() }
            if i == stripRow, !over.isHidden { Motion.cross(over, Island.Motion.shade); over.setNeedsDisplay() }
        }
        (zone == nil ? NSCursor.arrow : .pointingHand).set()
    }

    private func down(_ e: NSEvent) {
        let p = sheet.convert(e.locationInWindow, from: nil)
        point(p)
        guard let (i, v, q) = hit(p) else { return App.shared.send("page.none", in: id) }
        if let z = zones(v, i, seen.width).first(where: { $0.rect.contains(q) }), shows(v, i) { return App.shared.send(z.id, z.arg, in: id) }
        switch v.kind {
        case "file":
            // The strip that stays goes with its file, wherever that was.
            if !over.isHidden, i == stripRow { scroll.contentView.scroll(to: CGPoint(x: seen.minX, y: headHeight + CGFloat(v.top))) }
            App.shared.send("page.fold", String(i), in: id)
        case "by" where q.x < Self.side + authors: App.shared.send("page.blamed", String(i), in: id)
        case "line", "clash", "by":
            if e.modifierFlags.contains(.shift), let s = state, s.to > s.from {
                anchor = i < Int(s.from) ? Int(s.to) - 1 : Int(s.from)
            } else { anchor = i }
            // Twice: the whole run of changes round it.
            if e.clickCount == 2, let r = run(i) { anchor = nil; return choose(r.lowerBound, r.upperBound - 1) }
            choose(anchor!, i)
        default: App.shared.send("page.none", in: id)
        }
    }
    private func run(_ i: Int) -> Range<Int>? {
        func on(_ k: Int) -> Bool { view(k).map { $0.kind == "line" && $0.sign != " " } ?? false }
        guard on(i) else { return nil }
        var a = i, b = i + 1
        while on(a - 1) { a -= 1 }
        while on(b) { b += 1 }
        return a..<b
    }
    private func dragged(_ e: NSEvent) {
        guard anchor != nil else { return }
        sheet.autoscroll(with: e)
        let p = sheet.convert(e.locationInWindow, from: nil), b = seen
        let y = min(max(p.y, b.minY), b.maxY - 1)
        guard let i = row(at: y), let a = anchor, let v = view(i), ["line", "clash", "by"].contains(v.kind) else { return }
        if last != i { choose(a, i) }
    }
    private func choose(_ a: Int, _ b: Int) {
        last = b
        App.shared.run(App.shared.core.lines(window: id, from: UInt32(min(a, b)), to: UInt32(max(a, b) + 1)))
    }

    private func menu(_ p: CGPoint) -> NSMenu? {
        guard let (i, _, _) = hit(p) else { return nil }
        return Menus.shared.context("page", String(i), window: id)
    }

    // MARK: keys

    func focus() { window?.makeFirstResponder(sheet) }
    func pageDown() { by(seen.height - Island.Page.strip * 2) }

    private func to(_ y: CGFloat) {
        let b = seen, y = max(min(y, sheet.frame.height - b.height), 0)
        guard y != b.minY else { return }
        scroll.contentView.scroll(to: CGPoint(x: b.minX, y: y))
        scroll.reflectScrolledClipView(scroll.contentView)
    }
    private func by(_ d: CGFloat) { to(seen.minY + d) }

    fileprivate func key(_ e: NSEvent) -> Bool {
        let line = Island.Text.code.line ?? 20, b = seen, more = e.modifierFlags.contains(.shift)
        switch e.keyCode {
        case 125, 126:
            let d = e.keyCode == 125 ? 1 : -1
            if more, let s = state, s.to > s.from, let l = last {
                let a = l == Int(s.from) ? Int(s.to) - 1 : Int(s.from), n = l + d
                if let v = view(n), ["line", "clash", "by"].contains(v.kind) { choose(a, n) }
            } else if e.modifierFlags.contains(.option) { file(d) } else { by(CGFloat(d) * line * 2) }
        case 121: pageDown()
        case 49: if more { by(-(b.height - Island.Page.strip * 2)) } else { pageDown() }
        case 116: by(-(b.height - Island.Page.strip * 2))
        case 115: to(0)
        case 119: to(sheet.frame.height)
        case 53:
            if let s = state, s.to > s.from { App.shared.send("page.none", in: id) } else { App.shared.window(id)?.deeper(false); App.shared.window(id)?.list.focus() }
        case 123 where b.minX <= 0: App.shared.window(id)?.deeper(false); App.shared.window(id)?.list.focus()
        case 123, 124:
            let x = max(min(b.minX + (e.keyCode == 124 ? 60 : -60), sheet.frame.width - b.width), 0)
            scroll.contentView.scroll(to: CGPoint(x: x, y: b.minY))
            scroll.reflectScrolledClipView(scroll.contentView)
        case 48: App.shared.window(id)?.tab(back: more)
        default: return false
        }
        return true
    }
    /// To the next file, or the one before.
    private func file(_ d: Int) {
        let y = Double(seen.minY - headHeight), core = App.shared.core!
        let tops = core.pageFiles(id: id).map { core.pageTop(id: id, row: $0) }
        if let t = d > 0 ? tops.first(where: { $0 > y + 1 }) : tops.last(where: { $0 < y - 1 }) { to(headHeight + CGFloat(t)) } else if d < 0 { to(0) }
    }

    // MARK: for VoiceOver

    private func parts() -> [Any] {
        var out: [Any] = head.isHidden ? [] : [head]
        let b = seen
        for (k, v) in rows.enumerated() where v.kind != "gap" && layers[first + k] != nil {
            let i = first + k, y = headHeight + CGFloat(v.top)
            func add(_ role: NSAccessibility.Role, _ label: String, _ r: CGRect, _ act: @escaping () -> Void) {
                let p = Rows.Part()
                p.setAccessibilityRole(role)
                p.setAccessibilityLabel(label)
                p.setAccessibilityParent(sheet)
                p.setAccessibilityFrameInParentSpace(NSRect(x: r.minX, y: sheet.frame.height - r.maxY, width: r.width, height: r.height))
                p.act = act
                out.append(p)
            }
            let sign = switch v.sign { case "+": L("added") + ": "; case "-": L("gone") + ": "; default: "" }
            let id = id
            add(.staticText, v.kind == "file" ? "\(v.text), \(v.detail)" : v.kind == "line" ? sign + v.text : v.text, CGRect(x: b.minX, y: y, width: b.width, height: CGFloat(v.height))) { if v.kind == "file" { App.shared.send("page.fold", String(i), in: id) } }
            for z in zones(v, i, b.width) { add(.button, z.title, z.rect.offsetBy(dx: b.minX, dy: y)) { App.shared.send(z.id, z.arg, in: id) } }
        }
        return out
    }
}

/// Over the changes of a commit: what it says, who made it and when.
final class HeadView: Area {
    private let id: UInt32
    private let title = Text(.head3), body = Text(.row), chips = ChipsView(), who = Label(.small, \.dim), name = WordButton("", quiet: true), sums = Label(.number, \.dim)
    private let line = Area { $0.line }
    private(set) var state: PageHead?

    /// Text that can be chosen and copied.
    final class Text: NSTextView, Painted {
        let role: Island.Text
        init(_ role: Island.Text) {
            self.role = role
            let store = NSTextStorage(), l = NSLayoutManager(), box = NSTextContainer(size: NSSize(width: 100, height: 1e6))
            store.addLayoutManager(l)
            l.addTextContainer(box)
            box.widthTracksTextView = true
            box.lineFragmentPadding = 0
            super.init(frame: .zero, textContainer: box)
            isEditable = false
            drawsBackground = false
            textContainerInset = .zero
            isVerticallyResizable = false
            repaint()
        }
        required init?(coder: NSCoder) { fatalError() }
        func repaint() { font = role.native; textColor = Look.now.color(\.text); selectedTextAttributes = [.backgroundColor: NSColor.selectedTextBackgroundColor] }
        func say(_ s: String) { if string != s { string = s; repaint() } }
        func height(_ w: CGFloat) -> CGFloat {
            string.isEmpty || w <= 0 ? 0 : ceil(NSAttributedString(string: string, attributes: [.font: role.native]).boundingRect(with: CGSize(width: w, height: 1e6), options: [.usesLineFragmentOrigin, .usesFontLeading]).height)
        }
    }

    init(_ id: UInt32) {
        self.id = id
        super.init { $0.host }
        for v in [title, body, chips, who, name, sums, line] as [NSView] { addSubview(v) }
        name.toolTip = L("Copy Commit Name")
        name.press = { [weak self] in
            guard let self, let s = self.state, !s.oid.isEmpty else { return }
            App.shared.copy(s.oid)
            if let w = App.shared.window(id) { w.say(L("Copied")) }
        }
    }
    required init?(coder: NSCoder) { fatalError() }

    func show(_ h: PageHead) {
        guard h != state else { return }
        state = h
        title.say(h.title)
        body.say(h.body.trimmingCharacters(in: .newlines))
        chips.show(h.chips)
        var w = h.author
        if !h.committer.isEmpty { w += " · " + L("committed by {}", h.committer) }
        if h.time > 0 { w += " · " + Look.now.wholeTime(h.time) }
        who.stringValue = w
        who.toolTip = h.mail
        name.text = String(h.oid.prefix(8))
        name.isHidden = h.oid.isEmpty
        sums.stringValue = h.kind == "blame" ? "" : [App.shared.core.counted(files: h.files), h.added > 0 ? "+\(h.added.formatted())" : "", h.gone > 0 ? "−\(h.gone.formatted())" : ""].filter { !$0.isEmpty }.joined(separator: "   ")
        needsLayout = true
    }

    private static let side = Island.Page.blockX, gap: CGFloat = 6
    private func column(_ w: CGFloat) -> CGFloat { min(w - Self.side * 2, Island.Page.column) }
    func height(_ w: CGFloat) -> CGFloat {
        guard let s = state else { return 0 }
        let c = column(w)
        var h = Island.Page.blockY / 2 + title.height(c)
        if !s.author.isEmpty { h += Self.gap + Island.Row.secondHeight }
        if !s.body.isEmpty { h += Island.Page.between + body.height(c) }
        if !s.chips.isEmpty { h += Island.Page.between + ChipsView.row }
        if s.kind != "blame" { h += Island.Page.between + Island.Row.secondHeight }
        return h + Island.Page.blockX
    }
    override func layout() {
        super.layout()
        guard let s = state else { return }
        let w = column(bounds.width), x = Self.side
        var y = Island.Page.blockY / 2
        let th = title.height(w)
        title.frame = CGRect(x: x, y: y, width: w, height: th)
        y += th
        who.isHidden = s.author.isEmpty
        if !s.author.isEmpty {
            y += Self.gap
            let ww = min(who.wide, w - name.frame.width)
            who.frame = CGRect(x: x, y: y, width: ww, height: Island.Row.secondHeight)
            name.frame.origin = CGPoint(x: x + ww + 2, y: y + ((Island.Row.secondHeight - name.frame.height) / 2).rounded() - 1)
            y += Island.Row.secondHeight
        }
        let bh = body.height(w)
        body.isHidden = s.body.isEmpty
        if !s.body.isEmpty { y += Island.Page.between; body.frame = CGRect(x: x, y: y, width: w, height: bh); y += bh }
        chips.isHidden = s.chips.isEmpty
        if !s.chips.isEmpty { y += Island.Page.between; chips.frame = CGRect(x: x, y: y, width: w, height: ChipsView.row); y += ChipsView.row }
        sums.frame = CGRect(x: x, y: y + Island.Page.between, width: w, height: Island.Row.secondHeight)
    }
}

final class ChipsView: NSView, Painted {
    static let row: CGFloat = 18
    private var all: [ChipView] = []
    override var isFlipped: Bool { true }
    init() { super.init(frame: .zero); wantsLayer = true; layerContentsRedrawPolicy = .onSetNeedsDisplay }
    required init?(coder: NSCoder) { fatalError() }
    func repaint() { needsDisplay = true }
    func show(_ c: [ChipView]) { if c != all { all = c; needsDisplay = true; setAccessibilityLabel(c.map(\.name).joined(separator: ", ")) } }
    override func draw(_ r: NSRect) {
        guard let c = NSGraphicsContext.current?.cgContext else { return }
        var x: CGFloat = 0
        for h in all { x = chipOf(h, x: x, y: 0, height: Self.row, most: min(bounds.width - x, 240), c) }
    }
}
