import AppKit
import CoreText
import Islands

/// The settings the shell itself needs. The core keeps them all.
struct Prefs: Decodable, Equatable {
    var theme = "facets", look = "system", motion = "always"
    var context = 3, blank = false, tab = 4, group = true
    var fetch = 15, prune = true, tags = true, rebase = false, autostash = true, follow = true, pointers = false
    var editor = "", terminal = "Terminal"
}

/// The colours of one look, ready for layers.
struct Paint {
    var background, host, floating, text, dim, faint, accent, line, fill, row, rowHover, picked, selection, highlight, error: CGColor
    /// The ground of an added and of a gone line, and of what changed in it.
    var added, gone, addedWord, goneWord, addedInk: CGColor
    /// Two sides of a conflict.
    var ours, theirs: CGColor
    /// By the kind of a piece of text.
    var kinds: [CGColor]
    /// Repositories, and lines of the history.
    var facets: [CGColor]
    var hasFacets: Bool
    var dark: Bool

    init(_ theme: Island.Theme, dark: Bool) {
        let c = theme.colors(dark: dark)
        self.dark = dark
        background = c.background.native.cgColor
        host = c.host.native.cgColor
        floating = c.floating.native.cgColor
        text = c.text.native.cgColor
        dim = c.dim.native.cgColor
        faint = c.faint.native.cgColor
        accent = c.accent.native.cgColor
        line = c.line.native.cgColor
        fill = c.fill.native.cgColor
        row = c.row.native.cgColor
        rowHover = c.rowHover.native.cgColor
        picked = c.picked.native.cgColor
        selection = c.selection.native.cgColor
        highlight = c.highlight.native.cgColor
        error = c.error.native.cgColor
        let code = Code(dark: dark)
        // As strong as a facet's ground, in every theme.
        let part = Island.Theme.facets.colors(dark: dark).ground(.coral).a
        added = code.green.opacity(part).native.cgColor
        gone = c.error.opacity(part).native.cgColor
        addedWord = code.green.opacity(part * 2).native.cgColor
        goneWord = c.error.opacity(part * 2).native.cgColor
        addedInk = code.green.native.cgColor
        hasFacets = c.ground(.coral) != c.fill
        ours = hasFacets ? c.ground(.indigo).native.cgColor : c.accent.opacity(part).native.cgColor
        theirs = hasFacets ? c.ground(.amber).native.cgColor : c.fill.native.cgColor
        // In a theme of one colour the lines differ by their depth.
        facets = c.ground(.coral) != c.fill
            ? Island.Facet.allCases.map { c[$0].native.cgColor }
            : [0, 1, 0.45, 0.8, 0.25, 0.6].map { c.accent.mixed(with: c.faint, $0).native.cgColor }
        // Comments are read here, so they are stronger than Islands' `faint`.
        let comment = c.faint.mixed(with: c.dim, 0.65).native.cgColor
        func k(_ i: Island.Ink) -> CGColor { i.native.cgColor }
        // The order of `Kind` in core/dendrolith-lang/src/lex.rs.
        kinds = [text, comment, k(code.green), k(code.number), k(code.keyword), k(code.type), k(code.function), k(code.property), k(code.number), k(code.property), k(code.type), dim, text, text, text, k(code.green), k(code.function), k(code.keyword), k(code.green), error, faint, error]
    }

    /// Colours of code, the same in every theme: Islands has them for blocks of code.
    private struct Code {
        let keyword, green, number, type, function, property: Island.Ink
        init(dark: Bool) {
            func c(_ light: String, _ night: String) -> Island.Ink { Island.Ink(dark ? night : light)! }
            keyword = c("#A3358F", "#D98AC9")
            green = c("#3D7A2A", "#9CC58B")
            number = c("#A05A12", "#D9A772")
            type = c("#1D7F7A", "#7CC4C0")
            function = c("#2A66AE", "#7FB2E5")
            property = c("#7A6413", "#C3B07A")
        }
    }

    func facet(_ n: Int) -> CGColor { facets[n % facets.count] }
}

/// How everything looks now. Whoever draws asks `Look.now`.
@MainActor final class Look {
    static let now = Look()
    static let changed = Notification.Name("DendrolithLook")

    private(set) var prefs = Prefs()
    private(set) var theme = Island.Theme.facets
    private(set) var paint = Paint(.facets, dark: false)
    private(set) var words: [String: String] = [:]
    private(set) var locale = Locale.current
    private var stamp: UInt64 = .max
    private var watching: NSKeyValueObservation?

    func start(_ core: Core, language: String?) {
        words = core.words()
        if let language { locale = Locale(identifier: language == "ru" ? "ru_RU" : "en_GB") }
        read(core)
        repaint()
        watching = NSApp.observe(\.effectiveAppearance) { _, _ in
            DispatchQueue.main.async { MainActor.assumeIsolated { Look.now.repaint() } }
        }
    }

    /// Takes the settings in when they changed.
    func read(_ core: Core) {
        let new = core.settingsStamp()
        guard new != stamp else { return }
        stamp = new
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        guard let p = try? decoder.decode(Prefs.self, from: Data(core.settings().utf8)), p != prefs else { return }
        prefs = p
        theme = Island.Theme.all.first { $0.id == p.theme } ?? .facets
        let look: NSAppearance? = switch p.look {
        case "light": NSAppearance(named: .aqua)
        case "dark": NSAppearance(named: .darkAqua)
        default: nil
        }
        if NSApp.appearance?.name != look?.name { NSApp.appearance = look }
        repaint()
    }

    private func repaint() {
        paint = Paint(theme, dark: NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua)
        NotificationCenter.default.post(name: Look.changed, object: nil)
    }

    func word(_ s: String) -> String {
        if let w = words[s] { return w }
        // Tests look for these.
        if !words.isEmpty, App.shared.pretendsKeys, s.contains(where: { $0.isASCII && $0.isLetter }) { FileHandle.standardError.write(Data("NO WORD: \(s)\n".utf8)) }
        return s
    }

    /// Places change at once, or with a spring.
    var moves: Bool {
        switch prefs.motion {
        case "off": false
        case "system": !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        default: true
        }
    }
    var fades: Bool { prefs.motion != "off" }

    func color(_ key: KeyPath<Island.Colors, Island.Ink>) -> NSColor { theme.native(key) }

    // MARK: time

    private lazy var clock = format { $0.timeStyle = .short }
    private lazy var day = format { $0.setLocalizedDateFormatFromTemplate("EEE jm") }
    private lazy var date = format { $0.setLocalizedDateFormatFromTemplate("d MMM") }
    private lazy var old = format { $0.setLocalizedDateFormatFromTemplate("d MMM y") }
    private lazy var whole = format { $0.dateStyle = .long; $0.timeStyle = .short }
    private func format(_ set: (DateFormatter) -> Void) -> DateFormatter {
        let f = DateFormatter()
        f.locale = locale
        set(f)
        return f
    }
    /// As short as it can be said today.
    func time(_ seconds: Int64) -> String {
        let d = Date(timeIntervalSince1970: Double(seconds)), c = Calendar.current, ago = Date().timeIntervalSince(d)
        if c.isDateInToday(d) { return clock.string(from: d) }
        if ago > 0, ago < 6 * 86400 { return day.string(from: d) }
        return (ago < 300 * 86400 ? date : old).string(from: d)
    }
    func wholeTime(_ seconds: Int64) -> String { whole.string(from: Date(timeIntervalSince1970: Double(seconds))) }
}

/// A word of the interface in the language of the system.
@MainActor func L(_ s: String, _ with: String...) -> String {
    var out = Look.now.word(s)
    for w in with { if let r = out.range(of: "{}") { out.replaceSubrange(r, with: w) } }
    return out
}

@MainActor enum Motion {
    /// Things go to their new places. Sizes change once and only the picture moves.
    static func move(_ body: () -> Void, done: (@MainActor () -> Void)? = nil) {
        NSAnimationContext.runAnimationGroup { c in
            c.duration = Look.now.moves ? Island.Motion.move * 1.4 : 0
            c.timingFunction = spring
            c.allowsImplicitAnimation = Look.now.moves
            body()
        } completionHandler: {
            MainActor.assumeIsolated { done?() }
        }
    }
    /// The way a spring without a bounce goes.
    private static let spring = CAMediaTimingFunction(controlPoints: 0.2, 0.85, 0.25, 1)

    /// What is new stands in its place from the start.
    static func still(_ body: () -> Void) {
        NSAnimationContext.runAnimationGroup { c in
            c.duration = 0
            c.allowsImplicitAnimation = false
            body()
        }
    }

    static func fade(_ seconds: Double = Island.Motion.fade, _ body: () -> Void, done: (@MainActor () -> Void)? = nil) {
        NSAnimationContext.runAnimationGroup { c in
            c.duration = Look.now.fades ? seconds : 0
            c.timingFunction = CAMediaTimingFunction(name: .easeOut)
            c.allowsImplicitAnimation = true
            body()
        } completionHandler: {
            MainActor.assumeIsolated { done?() }
        }
    }

    static let curve = CAMediaTimingFunction(controlPoints: Float(Island.Motion.curve[0]), Float(Island.Motion.curve[1]), Float(Island.Motion.curve[2]), Float(Island.Motion.curve[3]))

    /// Adds the way from an old place to one already taken; several add up.
    static func slide(_ l: CALayer, _ key: String, from delta: CGFloat, spring: Bool, _ seconds: Double) {
        guard delta != 0, Look.now.moves else { return }
        let a: CABasicAnimation
        if spring {
            let s = CASpringAnimation(perceptualDuration: seconds, bounce: 0)
            s.duration = s.settlingDuration
            a = s
        } else {
            a = CABasicAnimation()
            a.duration = seconds
            a.timingFunction = curve
        }
        a.keyPath = key
        a.fromValue = delta
        a.toValue = 0
        a.isAdditive = true
        l.add(a, forKey: nil)
    }

    static func appear(_ l: CALayer, _ seconds: Double = Island.Motion.fade) {
        guard Look.now.fades else { return }
        let a = CABasicAnimation(keyPath: "opacity")
        a.fromValue = 0
        a.duration = seconds
        a.timingFunction = CAMediaTimingFunction(name: .easeOut)
        l.add(a, forKey: "appear")
    }

    /// It goes, and is taken away when it is gone.
    static func leave(_ l: CALayer, _ seconds: Double = Island.Motion.fade) {
        guard Look.now.fades else { return l.removeFromSuperlayer() }
        CATransaction.begin()
        CATransaction.setCompletionBlock { l.removeFromSuperlayer() }
        let a = CABasicAnimation(keyPath: "opacity")
        a.fromValue = l.presentation()?.opacity ?? l.opacity
        a.toValue = 0
        a.duration = seconds
        l.opacity = 0
        l.add(a, forKey: "leave")
        CATransaction.commit()
    }

    /// One look of a layer for another.
    static func cross(_ l: CALayer?, _ seconds: Double = Island.Motion.fade) {
        guard Look.now.fades, let l else { return }
        let a = CATransition()
        a.type = .fade
        a.duration = seconds
        l.add(a, forKey: "cross")
    }
}

/// A layer that changes at once unless it is told how.
class Quiet: CALayer {
    override init() { super.init() }
    override init(layer: Any) { super.init(layer: layer) }
    required init?(coder: NSCoder) { fatalError() }
    override func action(forKey event: String) -> (any CAAction)? { nil }
}

/// Writes and draws in rows. Places are from the left top corner, y goes down.
@MainActor enum Pen {
    static func line(_ s: String, _ role: Island.Text, _ color: CGColor) -> CTLine { line(s, role.native as CTFont, color) }
    static func line(_ s: String, _ font: CTFont, _ color: CGColor) -> CTLine {
        CTLineCreateWithAttributedString(NSAttributedString(string: s, attributes: [.init(kCTFontAttributeName as String): font, .init(kCTForegroundColorAttributeName as String): color]))
    }
    static func width(_ l: CTLine) -> CGFloat { CGFloat(CTLineGetTypographicBounds(l, nil, nil, nil)) }

    /// Writes a line in a box of a height, cut to a width. Gives how wide it became.
    @discardableResult static func write(_ s: String, _ role: Island.Text, _ color: CGColor, x: CGFloat, y: CGFloat, height: CGFloat, width most: CGFloat, right: Bool = false, middle: Bool = false, in c: CGContext) -> CGFloat {
        guard most > 0, !s.isEmpty else { return 0 }
        let font = role.native as CTFont
        return put(line(s, font, color), font, color, x: x, y: y, height: height, width: most, right: right, middle: middle, in: c)
    }

    @discardableResult static func put(_ l: CTLine, _ font: CTFont, _ color: CGColor, x: CGFloat, y: CGFloat, height: CGFloat, width most: CGFloat, right: Bool = false, middle: Bool = false, in c: CGContext) -> CGFloat {
        var l = l, w = width(l)
        if w > most {
            let dots = line("…", font, color)
            guard let cut = CTLineCreateTruncatedLine(l, Double(most), middle ? .middle : .end, dots) else { return 0 }
            l = cut
            w = min(width(l), most)
        }
        let up = CTFontGetAscent(font), down = CTFontGetDescent(font)
        c.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        c.textPosition = CGPoint(x: right ? x - w : x, y: (y + (height - up - down) / 2 + up).rounded())
        CTLineDraw(l, c)
        return w
    }

    private static var icons: [String: CGImage] = [:]
    /// The name of a symbol, its size, in the middle of a place.
    static func icon(_ name: String, _ size: CGFloat, _ color: CGColor, weight: NSFont.Weight = .regular, mid: CGPoint, in c: CGContext) {
        let k = "\(name) \(size) \(weight.rawValue)"
        let image = icons[k] ?? {
            let i = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: size, weight: weight))
            var r = CGRect(origin: .zero, size: i?.size ?? .zero)
            let g = i?.cgImage(forProposedRect: &r, context: nil, hints: [.ctm: AffineTransform(scale: 3)])
            icons[k] = g
            return g
        }()
        guard let image, let i = sizes[k] ?? measure(k, name, size, weight) else { return }
        let r = CGRect(x: mid.x - i.width / 2, y: mid.y - i.height / 2, width: i.width, height: i.height)
        c.saveGState()
        c.translateBy(x: r.minX, y: r.maxY)
        c.scaleBy(x: 1, y: -1)
        let b = CGRect(origin: .zero, size: r.size)
        c.clip(to: b, mask: mask(k, image))
        c.setFillColor(color)
        c.fill(b)
        c.restoreGState()
    }
    private static var sizes: [String: CGSize] = [:]
    private static func measure(_ k: String, _ name: String, _ size: CGFloat, _ weight: NSFont.Weight) -> CGSize? {
        let s = NSImage(systemSymbolName: name, accessibilityDescription: nil)?.withSymbolConfiguration(.init(pointSize: size, weight: weight))?.size
        sizes[k] = s
        return s
    }
    private static var masks: [String: CGImage] = [:]
    /// A picture of how much of the colour goes where.
    private static func mask(_ k: String, _ i: CGImage) -> CGImage {
        if let m = masks[k] { return m }
        let c = CGContext(data: nil, width: i.width, height: i.height, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue)!
        let a = CGContext(data: nil, width: i.width, height: i.height, bitsPerComponent: 8, bytesPerRow: i.width, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.alphaOnly.rawValue)!
        a.draw(i, in: CGRect(x: 0, y: 0, width: i.width, height: i.height))
        for y in 0..<i.height { memcpy(c.data! + y * c.bytesPerRow, a.data! + y * a.bytesPerRow, i.width) }
        let m = c.makeImage()!
        masks[k] = m
        return m
    }

    /// Round names of branches and tags. Gives where the next one begins.
    static func chip(_ s: String, icon: String = "", strong: Bool = false, x: CGFloat, y: CGFloat, height: CGFloat, most: CGFloat, ground: CGColor? = nil, in c: CGContext) -> CGFloat {
        let p = Look.now.paint, pad = Island.Radius.mark * 1.5, own: CGFloat = icon.isEmpty ? 0 : Island.Icon.small + 4
        guard most > pad * 2 + own + 16 else { return x }
        let font = Island.Text.caption.native as CTFont, color = strong ? p.accent : p.text, room = most - pad * 2 - own
        var l = line(s, font, color)
        if width(l) > room, let cut = CTLineCreateTruncatedLine(l, Double(room), .middle, line("…", font, color)) { l = cut }
        let w = width(l)
        let r = CGRect(x: x, y: y, width: ceil(w) + pad * 2 + own, height: height)
        c.setFillColor(ground ?? p.picked)
        c.addPath(CGPath(roundedRect: r, cornerWidth: height / 2, cornerHeight: height / 2, transform: nil))
        c.fillPath()
        if !icon.isEmpty { self.icon(icon, Island.Icon.small, strong ? p.accent : p.dim, mid: CGPoint(x: x + pad + Island.Icon.small / 2, y: y + height / 2), in: c) }
        put(l, font, color, x: x + pad + own, y: y, height: height, width: w + 1, in: c)
        return r.maxX + 4
    }

    static func round(_ r: CGRect, _ radius: CGFloat, _ color: CGColor, in c: CGContext) {
        c.setFillColor(color)
        c.addPath(CGPath(roundedRect: r, cornerWidth: min(radius, r.width / 2), cornerHeight: min(radius, r.height / 2), transform: nil))
        c.fillPath()
    }

    /// 0 off, 1 on, 2 in part.
    static func check(_ v: UInt32, _ r: CGRect, in c: CGContext) {
        let p = Look.now.paint
        if v == 0 {
            let s = Island.Stroke.check, b = r.insetBy(dx: s / 2, dy: s / 2)
            c.setStrokeColor(p.faint)
            c.setLineWidth(s)
            c.addPath(CGPath(roundedRect: b, cornerWidth: Island.Radius.mark - s / 2, cornerHeight: Island.Radius.mark - s / 2, transform: nil))
            c.strokePath()
            return
        }
        round(r, Island.Radius.mark, p.accent, in: c)
        icon(v == 1 ? "checkmark" : "minus", Island.Icon.small, p.host, weight: .bold, mid: CGPoint(x: r.midX, y: r.midY), in: c)
    }
}
