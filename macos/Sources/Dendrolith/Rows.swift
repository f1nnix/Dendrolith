import AppKit
import Islands

/// One row on the screen. It is drawn again only when it shows something else.
final class RowLayer: Quiet {
    var index = 0, key = "", mark = 0
    var paint: ((CGRect, CGContext) -> Void)?
    override func draw(in c: CGContext) {
        nonisolated(unsafe) let (me, c) = (self, c)
        MainActor.assumeIsolated {
            c.setAllowsFontSmoothing(true)
            c.setShouldSmoothFonts(false)
            if !me.contentsAreFlipped() {
                c.translateBy(x: 0, y: me.bounds.height)
                c.scaleBy(x: 1, y: -1)
            }
            me.paint?(me.bounds, c)
        }
    }
}

/// Rows of one height, as many as there may be: only those on the screen are
/// asked for and drawn. Sidebars, files, the history and the palette are this.
final class Rows: Area {
    let scroll = NSScrollView(), page = Page()
    private(set) var count = 0
    var rowHeight = Island.Row.height
    /// From the edges to the shade of a row.
    var inset: CGFloat = 0
    /// Room over the first and under the last one.
    var top: CGFloat = 0, bottom: CGFloat = 0
    let takesKeys: Bool

    // What the owner says of its rows.
    var load: (Range<Int>) -> Void = { _ in }
    var name: (Int) -> String = { String($0) }
    /// Another number when the row has to be drawn again.
    var mark: (Int) -> Int = { _ in 0 }
    var paint: (Int, CGRect, CGContext) -> Void = { _, _, _ in }
    var isPicked: (Int) -> Bool = { _ in false }
    /// Whether it can be pressed at all.
    var isLive: (Int) -> Bool = { _ in true }
    var says: (Int) -> (String, String) = { _ in ("", "") }
    var tip: (Int) -> String = { _ in "" }
    /// In the row, from its left top corner.
    var press: (Int, CGPoint, NSEvent?) -> Void = { _, _, _ in }
    var twice: (Int) -> Void = { _ in }
    var menuFor: (Int?) -> NSMenu? = { _ in nil }
    var key: (NSEvent) -> Bool = { _ in false }
    var pickedColor: KeyPath<Paint, CGColor> = \.row

    private var layers: [Int: RowLayer] = [:], spare: [RowLayer] = [], shades: [Quiet] = []
    private let hover = Quiet()
    private(set) var over: Int?
    private var lastWidth: CGFloat = 0

    final class Page: NSView {
        weak var rows: Rows?
        override var isFlipped: Bool { true }
        override var wantsUpdateLayer: Bool { true }
        override func updateLayer() {}
        override var acceptsFirstResponder: Bool { rows?.takesKeys ?? false }
        override func keyDown(with e: NSEvent) { if rows?.key(e) != true { super.keyDown(with: e) } }
        override func mouseDown(with e: NSEvent) {
            guard let rows else { return }
            if rows.takesKeys { window?.makeFirstResponder(self) }
            let p = convert(e.locationInWindow, from: nil)
            guard let i = rows.row(at: p.y), rows.isLive(i) else { return }
            if e.clickCount == 2 { return rows.twice(i) }
            rows.press(i, CGPoint(x: p.x, y: p.y - rows.y(i)), e)
        }
        override func menu(for e: NSEvent) -> NSMenu? {
            guard let rows else { return nil }
            return rows.menuFor(rows.row(at: convert(e.locationInWindow, from: nil).y))
        }
        override func mouseMoved(with e: NSEvent) { rows?.point(convert(e.locationInWindow, from: nil)) }
        override func mouseEntered(with e: NSEvent) { rows?.point(convert(e.locationInWindow, from: nil)) }
        override func mouseExited(with e: NSEvent) { rows?.point(nil) }
        override func accessibilityChildren() -> [Any]? { rows?.parts() }
        @objc func copy(_ s: Any?) { rows?.copies?() }
        override func selectAll(_ s: Any?) { rows?.all?() }
        override func responds(to s: Selector!) -> Bool {
            if s == #selector(copy(_:)) { return MainActor.assumeIsolated { rows?.copies != nil } }
            if s == #selector(selectAll(_:)) { return MainActor.assumeIsolated { rows?.all != nil } }
            return super.responds(to: s)
        }
    }
    var copies: (() -> Void)?, all: (() -> Void)?

    init(takesKeys: Bool = false) {
        self.takesKeys = takesKeys
        super.init()
        page.rows = self
        page.wantsLayer = true
        page.layerContentsRedrawPolicy = .never
        page.setAccessibilityElement(true)
        page.setAccessibilityRole(.list)
        scroll.documentView = page
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.automaticallyAdjustsContentInsets = false
        scroll.verticalScrollElasticity = .allowed
        scroll.horizontalScrollElasticity = .none
        addSubview(scroll)
        hover.cornerRadius = Island.Radius.row
        hover.cornerCurve = .continuous
        hover.opacity = 0
        hover.zPosition = -2
        page.layer?.addSublayer(hover)
        page.addTrackingArea(NSTrackingArea(rect: .zero, options: [.inVisibleRect, .mouseEnteredAndExited, .mouseMoved, .activeInKeyWindow], owner: page))
        scroll.contentView.postsBoundsChangedNotifications = true
        NotificationCenter.default.addObserver(self, selector: #selector(scrolled), name: NSView.boundsDidChangeNotification, object: scroll.contentView)
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }

    override func repaint() {
        super.repaint()
        hover.backgroundColor = Look.now.paint.rowHover
        for s in shades { s.backgroundColor = Look.now.paint[keyPath: pickedColor] }
        for (_, l) in layers { l.setNeedsDisplay() }
    }
    override func layout() {
        super.layout()
        scroll.frame = bounds
        size()
        fill(animated: false, again: bounds.width != lastWidth)
        lastWidth = bounds.width
    }
    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        for l in layers.values + spare { l.contentsScale = window?.backingScaleFactor ?? 2; l.setNeedsDisplay() }
    }

    private func size() {
        let s = CGSize(width: bounds.width, height: max(height, bounds.height))
        if page.frame.size != s { page.setFrameSize(s) }
    }
    var height: CGFloat { top + CGFloat(count) * rowHeight + bottom }
    func y(_ i: Int) -> CGFloat { top + CGFloat(i) * rowHeight }
    func row(at y: CGFloat) -> Int? {
        let i = Int(((y - top) / rowHeight).rounded(.down))
        return y >= top && i < count ? i : nil
    }
    var visible: Range<Int> {
        let v = CGRect(origin: scroll.contentView.bounds.origin, size: bounds.size)
        let a = min(max(Int((v.minY - top) / rowHeight), 0), count)
        return a..<max(min(Int(((v.maxY - top) / rowHeight).rounded(.up)), count), a)
    }

    /// Takes in that the rows are others. Those that stay move to their new
    /// places, new ones fade in.
    func show(_ n: Int, animated: Bool) {
        count = n
        size()
        // A list that became shorter doesn't stay behind its end.
        let most = max(page.frame.height - bounds.height, 0)
        if scroll.contentView.bounds.minY > most { scroll.contentView.scroll(to: CGPoint(x: 0, y: most)) }
        fill(animated: animated && window != nil, again: false)
        if let o = over { over = nil; setOver(o < n ? o : nil) }
    }

    @objc private func scrolled() {
        fill(animated: false, again: false)
        if over != nil, let w = window { point(page.convert(w.mouseLocationOutsideOfEventStream, from: nil)) }
    }

    private func fill(animated: Bool, again: Bool) {
        let seen = visible
        if !seen.isEmpty { load(seen) }
        let scale = window?.backingScaleFactor ?? 2
        var new: [Int: RowLayer] = [:], left = layers, byName: [String: Int] = [:]
        if animated { for (i, l) in layers { byName[l.key] = i } }
        for i in seen {
            let n = name(i), m = mark(i)
            // The same row, wherever it was; else one that isn't needed any more.
            let from = animated ? byName[n].flatMap { left[$0] == nil ? nil : $0 } : (left[i] != nil ? i : nil)
            let l: RowLayer
            var fresh = false
            if let from, let x = left.removeValue(forKey: from) {
                l = x
            } else {
                l = spare.popLast() ?? RowLayer()
                fresh = true
                if l.superlayer == nil { page.layer?.addSublayer(l) }
                l.opacity = 1
                l.isHidden = false
                l.removeAllAnimations()
            }
            let f = CGRect(x: 0, y: y(i), width: bounds.width, height: rowHeight)
            let was = l.frame
            if l.contentsScale != scale { l.contentsScale = scale }
            if was != f { l.frame = f }
            l.paint = { [weak self] r, c in self?.paint(i, r, c) }
            if fresh || again || l.mark != m || l.key != n {
                if animated, !fresh, l.mark != m { Motion.cross(l) }
                l.setNeedsDisplay()
            }
            (l.index, l.key, l.mark) = (i, n, m)
            if animated {
                if fresh { Motion.appear(l) } else if was.minY != f.minY { Motion.slide(l, "position.y", from: was.minY - f.minY, spring: true, Island.Motion.move) }
            }
            new[i] = l
        }
        for (_, l) in left {
            if animated, Look.now.fades { Motion.leave(l) } else { l.isHidden = true; l.paint = nil; spare.append(l) }
        }
        layers = new
        shade(animated: animated)
    }

    /// Only what is picked is another.
    func pick(animated: Bool = true) {
        for (i, l) in layers {
            let m = mark(i)
            if l.mark != m { l.mark = m; l.setNeedsDisplay() }
        }
        shade(animated: animated)
    }

    /// Neighbours that are picked have one shade.
    private func shade(animated: Bool) {
        var runs: [CGRect] = []
        for i in visible where isPicked(i) {
            let r = CGRect(x: inset, y: y(i), width: bounds.width - inset * 2, height: rowHeight)
            if let l = runs.last, l.maxY == r.minY { runs[runs.count - 1] = l.union(r) } else { runs.append(r) }
        }
        let slides = animated && shades.count == 1 && runs.count == 1 && shades[0].opacity == 1
        while shades.count > max(runs.count, 1) { shades.removeLast().removeFromSuperlayer() }
        while shades.count < runs.count {
            let s = Quiet()
            s.cornerRadius = Island.Radius.row
            s.cornerCurve = .continuous
            s.zPosition = -1
            s.backgroundColor = Look.now.paint[keyPath: pickedColor]
            page.layer?.insertSublayer(s, at: 0)
            shades.append(s)
        }
        if runs.isEmpty { shades.first?.opacity = 0 }
        for (s, r) in zip(shades, runs) {
            let old = s.frame
            s.frame = r
            s.opacity = 1
            if slides, old.height == r.height, old.minY != r.minY { Motion.slide(s, "position.y", from: old.minY - r.minY, spring: false, Island.Motion.glide) }
        }
    }

    private func point(_ p: CGPoint?) { setOver(p.flatMap { row(at: $0.y) }) }
    private func setOver(_ i: Int?) {
        guard i != over else { return }
        over = i
        page.toolTip = i.map(tip).flatMap { $0.isEmpty ? nil : $0 }
        let on = i.map { isLive($0) && !isPicked($0) } ?? false
        CATransaction.begin()
        CATransaction.setAnimationDuration(Look.now.fades ? Island.Motion.shade : 0)
        if on, let i { hover.frame = CGRect(x: inset, y: y(i), width: bounds.width - inset * 2, height: rowHeight) }
        let a = CABasicAnimation(keyPath: "opacity")
        a.fromValue = hover.opacity
        hover.opacity = on ? 1 : 0
        if Look.now.fades { hover.add(a, forKey: "shade") }
        CATransaction.commit()
    }

    /// Scrolls as little as it must.
    func reveal(_ i: Int) {
        guard i >= 0, i < count else { return }
        let v = CGRect(origin: scroll.contentView.bounds.origin, size: bounds.size)
        var to = v.minY
        if y(i) - (i == 0 ? top : 0) < v.minY { to = y(i) - (i == 0 ? top : 0) } else if y(i) + rowHeight > v.maxY { to = y(i) + rowHeight - v.height + (i == count - 1 ? bottom : 0) }
        guard to != v.minY else { return }
        scroll.contentView.scroll(to: CGPoint(x: 0, y: max(min(to, page.frame.height - v.height), 0)))
        scroll.reflectScrolledClipView(scroll.contentView)
    }
    func toTop() {
        scroll.contentView.scroll(to: .zero)
        scroll.reflectScrolledClipView(scroll.contentView)
    }

    // MARK: for VoiceOver

    final class Part: NSAccessibilityElement {
        nonisolated(unsafe) var act: () -> Void = {}
        override func accessibilityPerformPress() -> Bool { act(); return true }
    }
    private func parts() -> [Any] {
        visible.map { i in
            let p = Part(), (what, more) = says(i)
            p.setAccessibilityRole(.row)
            p.setAccessibilityLabel(what)
            if !more.isEmpty { p.setAccessibilityHelp(more) }
            p.setAccessibilitySelected(isPicked(i))
            p.setAccessibilityParent(page)
            p.setAccessibilityFrameInParentSpace(NSRect(x: 0, y: page.frame.height - y(i) - rowHeight, width: bounds.width, height: rowHeight))
            p.act = { [weak self] in MainActor.assumeIsolated { self?.press(i, CGPoint(x: (self?.bounds.width ?? 0) / 2, y: 4), nil) } }
            return p
        }
    }
}
