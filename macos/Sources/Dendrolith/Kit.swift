import AppKit
import Islands

/// Takes its colours again when the theme or the look changed.
@MainActor protocol Painted: NSView { func repaint() }

extension NSView {
    func repaintAll() {
        (self as? any Painted)?.repaint()
        for v in subviews { v.repaintAll() }
    }
}

/// A plain area with a colour of the theme.
class Area: NSView, Painted {
    var color: ((Paint) -> CGColor)? { didSet { repaint() } }
    init(_ color: ((Paint) -> CGColor)? = nil) {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .never
        self.color = color
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }
    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }
    override func updateLayer() {}
    func repaint() { layer?.backgroundColor = color?(Look.now.paint) }
}

/// The empty part of a bar: it drags the window, and two clicks do what the
/// system is set to do with a title bar.
final class Grip: Area {
    var twice: (() -> Void)?
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func mouseDown(with event: NSEvent) {
        guard let window else { return }
        guard event.clickCount == 2 else { return window.performDrag(with: event) }
        if let twice { return twice() }
        switch UserDefaults.standard.string(forKey: "AppleActionOnDoubleClick") {
        case "Minimize": window.performMiniaturize(nil)
        case "None": break
        default: window.performZoom(nil)
        }
    }
}

/// Catches the pointer over a line between two panels and moves with it.
final class Splitter: Area {
    var value: () -> CGFloat = { 0 }, drag: (CGFloat) -> Void = { _ in }, reset: () -> Void = {}
    var isVertical = true { didSet { window?.invalidateCursorRects(for: self) } }
    private var start: (at: CGFloat, value: CGFloat)?
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func resetCursorRects() { addCursorRect(bounds, cursor: isVertical ? .resizeLeftRight : .resizeUpDown) }
    private func at(_ e: NSEvent) -> CGFloat { isVertical ? e.locationInWindow.x : -e.locationInWindow.y }
    override func mouseDown(with e: NSEvent) {
        if e.clickCount == 2 { return reset() }
        start = (at(e), value())
    }
    override func mouseDragged(with e: NSEvent) { if let start { drag(start.value + at(e) - start.at) } }
    override func mouseUp(with e: NSEvent) { start = nil }
}

/// Draws from edge to edge: the system's own cell keeps 2 points at each side
/// and doesn't count them.
private final class LabelCell: NSTextFieldCell {
    private var text: NSAttributedString {
        let s = NSMutableAttributedString(attributedString: attributedStringValue), p = NSMutableParagraphStyle()
        p.alignment = alignment
        p.lineBreakMode = wraps ? .byWordWrapping : lineBreakMode
        s.addAttribute(.paragraphStyle, value: p, range: NSRange(location: 0, length: s.length))
        return s
    }
    override func drawInterior(withFrame f: NSRect, in v: NSView) { text.draw(with: f, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine]) }
    override func select(withFrame r: NSRect, in v: NSView, editor: NSText, delegate: Any?, start: Int, length: Int) {
        super.select(withFrame: r.offsetBy(dx: -2, dy: 0).insetBy(dx: 0, dy: 0), in: v, editor: editor, delegate: delegate, start: start, length: length)
    }
}

/// A line of text that isn't edited.
final class Label: NSTextField, Painted {
    override class var cellClass: AnyClass? { get { LabelCell.self } set {} }
    var ink: KeyPath<Island.Colors, Island.Ink> { didSet { repaint() } }
    init(_ role: Island.Text, _ ink: KeyPath<Island.Colors, Island.Ink> = \.text, _ text: String = "") {
        self.ink = ink
        super.init(frame: .zero)
        isEditable = false
        isSelectable = false
        isBordered = false
        drawsBackground = false
        font = role.native
        lineBreakMode = .byTruncatingTail
        cell?.truncatesLastVisibleLine = true
        maximumNumberOfLines = 1
        stringValue = text
        wantsLayer = true
        // While its place changes the letters keep their shape, and only the
        // layer moves: otherwise AppKit steps the frame itself.
        layerContentsPlacement = .left
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }
    func repaint() { textColor = Look.now.color(ink) }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    /// The words are cut to the new width at once, also on the way there.
    override func setFrameSize(_ s: NSSize) {
        if s != frame.size { needsDisplay = true }
        super.setFrameSize(s)
    }
    var wide: CGFloat { stringValue.isEmpty ? 0 : ceil(attributedStringValue.size().width) + 1 }
    /// Another text fades in the place of the old one.
    func say(_ s: String, fades: Bool = true) {
        guard s != stringValue else { return }
        if fades, window != nil { Motion.cross(layer) }
        stringValue = s
    }
}

/// Something to press, with a shade under the pointer.
class Pressed: NSControl, Painted {
    var press: () -> Void = {}
    var isOn = false { didSet { if isOn != oldValue { shade(); setAccessibilityValue(isOn ? 1 : 0) } } }
    private(set) var isOver = false { didSet { if isOver != oldValue { shade() } } }
    private var isDown = false { didSet { shade() } }
    /// Opens a menu: at once, not when the button is let go.
    var opensMenu = false

    init(_ name: String) {
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        layer?.cornerRadius = Island.Radius.control
        layer?.cornerCurve = .continuous
        toolTip = name
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(name)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.inVisibleRect, .mouseEnteredAndExited, .activeInKeyWindow], owner: self))
    }
    required init?(coder: NSCoder) { fatalError() }
    override var isFlipped: Bool { true }
    override var isEnabled: Bool { didSet { alphaValue = isEnabled ? 1 : 0.35; shade() } }
    override var mouseDownCanMoveWindow: Bool { false }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    func repaint() { needsDisplay = true; shade() }

    var normal: CGColor { Look.now.paint.row.copy(alpha: 0) ?? Look.now.paint.row }
    var shaded: CGColor { Look.now.paint.row }
    var lit: Bool { isOn || isDown || (isOver && isEnabled) }
    func shade() {
        guard let layer else { return }
        CATransaction.begin()
        CATransaction.setAnimationDuration(Look.now.fades ? Island.Motion.shade : 0)
        let c = lit ? shaded : normal
        let a = CABasicAnimation(keyPath: "backgroundColor")
        a.fromValue = layer.presentation()?.backgroundColor ?? layer.backgroundColor
        layer.backgroundColor = c
        if Look.now.fades { layer.add(a, forKey: "shade") }
        CATransaction.commit()
    }

    override func mouseEntered(with e: NSEvent) { isOver = true }
    override func mouseExited(with e: NSEvent) { isOver = false }
    override func mouseDown(with e: NSEvent) {
        guard isEnabled else { return }
        if opensMenu { isDown = true; press(); isDown = false; isOver = false; return }
        isDown = true
        while let n = window?.nextEvent(matching: [.leftMouseUp, .leftMouseDragged]) {
            let inside = bounds.contains(convert(n.locationInWindow, from: nil))
            if n.type == .leftMouseUp {
                isDown = false
                if inside { press() }
                return
            }
            if isDown != inside { isDown = inside }
        }
    }
    override func accessibilityPerformPress() -> Bool {
        guard isEnabled else { return false }
        press()
        return true
    }
    override func viewDidHide() { super.viewDidHide(); isOver = false }
}

/// An icon of a bar, with a number beside it when there is one to say.
final class BarButton: Pressed {
    private let image = NSImageView(), label = Label(.number, \.dim)
    var symbol: String { didSet { if symbol != oldValue { draw_() } } }
    /// Tells its bar that it became wider or narrower.
    var sized: () -> Void = {}
    var number = 0 {
        didSet {
            guard number != oldValue else { return }
            label.say(number > 0 ? number.formatted() : "", fades: window != nil)
            setAccessibilityValue(number)
            sized()
        }
    }
    var wide: CGFloat { Island.Button.width + (number > 0 ? label.wide + 4 : 0) }

    init(_ symbol: String, _ name: String, size: CGFloat = Island.Icon.bar, _ press: @escaping () -> Void = {}) {
        self.symbol = symbol
        super.init(name)
        self.press = press
        image.symbolConfiguration = .init(pointSize: size, weight: .regular)
        image.imageScaling = .scaleNone
        image.layerContentsRedrawPolicy = .onSetNeedsDisplay
        image.setAccessibilityElement(false)
        label.setAccessibilityElement(false)
        addSubview(image)
        addSubview(label)
        draw_()
        repaint()
        setFrameSize(NSSize(width: Island.Button.width, height: Island.Button.height))
    }
    required init?(coder: NSCoder) { fatalError() }
    private func draw_() { image.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil) }
    override func layout() {
        super.layout()
        image.frame = CGRect(x: 0, y: 0, width: Island.Button.width, height: bounds.height)
        let h = label.intrinsicContentSize.height
        label.frame = CGRect(x: Island.Button.width - 3, y: ((bounds.height - h) / 2).rounded(), width: label.wide, height: h)
    }
    override func hitTest(_ p: NSPoint) -> NSView? { super.hitTest(p) == nil ? nil : self }
    override func repaint() { super.repaint(); image.contentTintColor = Look.now.color(\.dim) }
}

/// The one button that is filled.
final class MainButton: Pressed {
    let label = Label(.button, \.host)
    init(_ text: String, _ press: @escaping () -> Void = {}) {
        super.init(text)
        toolTip = nil
        self.press = press
        layer?.cornerRadius = Island.Radius.floating
        addSubview(label)
        label.stringValue = text
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }
    var text: String {
        get { label.stringValue }
        set { if newValue != label.stringValue { label.say(newValue, fades: window != nil); setAccessibilityLabel(newValue); needsLayout = true } }
    }
    var wide: CGFloat { label.wide + Island.Button.pad * 2 }
    static let tall = ceil(NSLayoutManager().defaultLineHeight(for: Island.Text.button.native)) + Island.Button.padY * 2
    override var normal: CGColor { Look.now.paint.accent }
    override var shaded: CGColor { Look.now.paint.accent.copy(alpha: 0.85) ?? Look.now.paint.accent }
    override func layout() {
        super.layout()
        let h = label.intrinsicContentSize.height, w = min(label.wide, bounds.width - 12)
        label.frame = CGRect(x: ((bounds.width - w) / 2).rounded(), y: ((bounds.height - h) / 2).rounded(), width: w, height: h)
    }
    override func hitTest(_ p: NSPoint) -> NSView? { super.hitTest(p) == nil ? nil : self }
}

/// Words to press: in the accent in a panel, quiet in a strip.
final class WordButton: Pressed {
    let label: Label
    var pad: CGFloat = 8

    init(_ text: String, quiet: Bool = false, _ press: @escaping () -> Void = {}) {
        label = Label(.small, quiet ? \.dim : \.accent, text)
        super.init(text)
        toolTip = nil
        self.press = press
        addSubview(label)
        fit()
    }
    required init?(coder: NSCoder) { fatalError() }
    var text: String {
        get { label.stringValue }
        set { if newValue != label.stringValue { label.stringValue = newValue; setAccessibilityLabel(newValue); fit() } }
    }
    private func fit() { setFrameSize(NSSize(width: label.wide + pad * 2, height: Island.Button.height)); needsLayout = true }
    override func layout() {
        super.layout()
        let h = label.intrinsicContentSize.height
        label.frame = CGRect(x: pad, y: ((bounds.height - h) / 2).rounded(), width: max(bounds.width - pad * 2, 0), height: h)
    }
    override func hitTest(_ p: NSPoint) -> NSView? { super.hitTest(p) == nil ? nil : self }
}

/// A field without a border, on a shade.
final class Field: Area, NSTextFieldDelegate {
    let input = Input()
    var changed: (String) -> Void = { _ in }
    /// The selectors of keys that aren't letters; true if it was taken.
    var key: (String) -> Bool = { _ in false }
    private let icon: NSImageView?
    var room: CGFloat = 0 { didSet { needsLayout = true } }

    final class Input: NSTextField {
        override func becomeFirstResponder() -> Bool {
            let ok = super.becomeFirstResponder()
            (currentEditor() as? NSTextView)?.insertionPointColor = Look.now.color(\.accent)
            return ok
        }
    }

    init(_ hint: String, icon symbol: String? = nil, plain: Bool = false, role: Island.Text = .row) {
        icon = symbol.map { NSImageView(image: NSImage(systemSymbolName: $0, accessibilityDescription: nil)!) }
        super.init(plain ? nil : { $0.row })
        layer?.cornerRadius = Island.Radius.control
        layer?.cornerCurve = .continuous
        input.isBordered = false
        input.drawsBackground = false
        input.focusRingType = .none
        input.font = role.native
        input.delegate = self
        input.cell?.isScrollable = true
        input.cell?.wraps = false
        input.cell?.usesSingleLineMode = true
        input.setAccessibilityLabel(hint)
        self.hint = hint
        addSubview(input)
        if let icon {
            icon.symbolConfiguration = .init(pointSize: plain ? Island.Icon.field : Island.Icon.row, weight: .regular)
            addSubview(icon)
        }
        repaint()
    }
    required init?(coder: NSCoder) { fatalError() }

    var hint = "" { didSet { repaint() } }
    override func repaint() {
        super.repaint()
        input.textColor = Look.now.color(\.text)
        input.placeholderAttributedString = NSAttributedString(string: hint, attributes: [.foregroundColor: Look.now.color(\.faint), .font: input.font as Any])
        icon?.contentTintColor = Look.now.color(\.dim)
    }

    var text: String {
        get { input.stringValue }
        set { if input.stringValue != newValue { input.stringValue = newValue } }
    }
    var isEdited: Bool { input.currentEditor() != nil }
    /// Room left of the text; the palette's field needs more.
    var lead: CGFloat = 8 { didSet { needsLayout = true } }

    override func layout() {
        super.layout()
        let h = input.intrinsicContentSize.height
        var x = lead
        if let icon {
            icon.frame = CGRect(x: lead == 8 ? 6 : 16, y: 0, width: 18, height: bounds.height)
            x = lead == 8 ? 28 : lead
        }
        input.frame = CGRect(x: x - 2, y: ((bounds.height - h) / 2).rounded(), width: max(bounds.width - x - 6 - room, 10), height: h)
    }

    func focus() {
        window?.makeFirstResponder(input)
        input.currentEditor()?.selectAll(nil)
    }

    func controlTextDidChange(_ n: Notification) {
        if (input.currentEditor() as? NSTextView)?.hasMarkedText() == true { return }
        changed(input.stringValue)
    }
    func control(_ c: NSControl, textView: NSTextView, doCommandBy s: Selector) -> Bool { key(NSStringFromSelector(s)) }
    override func mouseDown(with e: NSEvent) { window?.makeFirstResponder(input) }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .iBeam) }
}

extension NSView {
    /// What it looks like now, as a picture.
    func picture(_ scale: CGFloat = 2) -> NSImage {
        let i = NSImage(size: bounds.size)
        guard bounds.width > 0, bounds.height > 0, let r = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(bounds.width * scale), pixelsHigh: Int(bounds.height * scale), bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0), let c = NSGraphicsContext(bitmapImageRep: r) else { return i }
        r.size = bounds.size
        c.cgContext.scaleBy(x: scale, y: scale)
        if isFlipped {
            c.cgContext.translateBy(x: 0, y: bounds.height)
            c.cgContext.scaleBy(x: 1, y: -1)
        }
        layer?.render(in: c.cgContext)
        i.addRepresentation(r)
        return i
    }
}
