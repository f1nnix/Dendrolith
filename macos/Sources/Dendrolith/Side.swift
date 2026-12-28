import AppKit
import Islands

/// On the background: which repository, and which place in it.
final class SidePanel: Area {
    let repos: Tree, places: Tree
    private let line = Splitter(), grip = Grip()
    private let gear: BarButton, plus: BarButton
    private let id: UInt32
    private var stamp: UInt64 = .max
    /// How much of the height the repositories take at most.
    private var part = CGFloat(App.shared.keeps?.object(forKey: "repos") as? Double ?? 0.5)

    init(_ id: UInt32) {
        self.id = id
        repos = Tree(id)
        places = Tree(id)
        gear = BarButton("gearshape", L("Settings")) { App.shared.dialogs.settings(App.shared.window(id)?.window) }
        plus = BarButton("plus", L("Open or add")) {}
        super.init()
        for v in [repos, places, grip, line, gear, plus] as [NSView] { addSubview(v) }
        repos.rows.page.setAccessibilityLabel(L("Repositories"))
        places.rows.page.setAccessibilityLabel(L("Places"))
        plus.opensMenu = true
        plus.press = { [weak self] in
            guard let self else { return }
            let m = Menus.shared.menu([("Open…", "file.open"), ("Clone…", "file.clone"), ("New Repository…", "file.create"), ("", ""), ("Add Submodule…", "sub.add"), ("Add Working Copy…", "tree.add"), ("Add Remote…", "remote.add"), ("", ""), ("New Branch…", "branch.new")], window: id)
            m.popUp(positioning: nil, at: NSPoint(x: 0, y: -4), in: self.plus)
        }
        line.isVertical = false
        line.value = { [weak self] in self?.repos.frame.height ?? 0 }
        line.drag = { [weak self] v in
            guard let self, self.room > 0 else { return }
            self.part = min(max(v / self.room, 0.15), 0.85)
            App.shared.keeps?.set(Double(self.part), forKey: "repos")
            self.needsLayout = true
        }
        line.reset = { [weak self] in self?.part = 0.5; self?.needsLayout = true }
        repos.next = { [weak self] in self?.places }
        places.next = { [weak self] in self?.repos }
    }
    required init?(coder: NSCoder) { fatalError() }

    private var room: CGFloat { max(bounds.height - Island.Window.bar - Island.Window.gap - Island.Row.foot, 0) }

    func show(_ s: WindowState, animated: Bool) {
        guard s.sideStamp != stamp else { return }
        stamp = s.sideStamp
        let all = App.shared.core.side(id: id), old = repos.rows.count
        repos.show(all.repos, animated: animated)
        places.show(all.places, animated: animated)
        if old != repos.rows.count { if animated { Motion.move { self.place() } } else { place() } }
    }

    override func layout() { super.layout(); place() }
    private func place() {
        let top = Island.Window.bar + Island.Window.gap, w = bounds.width
        grip.frame = CGRect(x: 0, y: 0, width: w, height: top)
        let h = min(repos.rows.height, (room * part).rounded())
        repos.frame = CGRect(x: 0, y: top, width: w, height: h)
        let y = top + h + Island.Window.gap
        line.frame = CGRect(x: 0, y: y - Island.Window.gap, width: w, height: Island.Window.splitter)
        places.frame = CGRect(x: 0, y: y, width: w, height: max(bounds.height - y - Island.Row.foot, 0))
        let by = bounds.height - Island.Row.foot + (Island.Row.foot - Island.Button.height) / 2
        gear.frame = CGRect(x: 0, y: by, width: Island.Button.width, height: Island.Button.height)
        plus.frame = CGRect(x: Island.Button.step, y: by, width: Island.Button.width, height: Island.Button.height)
    }
}

/// Rows of the sidebar, with folds and numbers.
final class Tree: Area {
    let rows = Rows(takesKeys: true)
    private(set) var all: [SideRow] = []
    private let id: UInt32
    var next: () -> Tree? = { nil }

    init(_ id: UInt32) {
        self.id = id
        super.init()
        addSubview(rows)
        rows.name = { [weak self] i in self?.all[i].nameOf ?? "" }
        rows.mark = { [weak self] i in self?.all[i].hashValue ?? 0 }
        rows.paint = { [weak self] i, r, c in if let self, i < self.all.count { Tree.paint(self.all[i], r, c) } }
        rows.isPicked = { [weak self] i in self?.all[i].picked ?? false }
        rows.tip = { [weak self] i in self?.all[i].tip ?? "" }
        rows.says = { [weak self] i in self?.all[i].says ?? ("", "") }
        rows.press = { [weak self] i, p, _ in
            guard let self, i < self.all.count else { return }
            let r = self.all[i]
            if r.fold > 0, p.x < CGFloat(r.depth) * Island.Row.indent + Island.Row.icon { return App.shared.send("side.fold", r.foldKey, in: id) }
            App.shared.send(r.id, r.arg, in: id)
        }
        rows.twice = { [weak self] i in
            guard let self, i < self.all.count else { return }
            let r = self.all[i]
            if !r.twice.isEmpty { App.shared.send(r.twice, r.arg, in: id) } else if r.fold > 0 { App.shared.send("side.fold", r.foldKey, in: id) }
        }
        rows.menuFor = { [weak self] i in
            guard let self, let i, i < self.all.count, !self.all[i].menu.isEmpty else { return nil }
            let r = self.all[i]
            return Menus.shared.context(r.menu, r.kind == "section" ? r.detail : r.arg, window: id)
        }
        rows.key = { [weak self] e in self?.key(e) ?? false }
    }
    required init?(coder: NSCoder) { fatalError() }
    override func layout() { super.layout(); rows.frame = bounds }

    func show(_ new: [SideRow], animated: Bool) {
        guard new != all else { return }
        all = new
        rows.show(new.count, animated: animated)
    }

    private func key(_ e: NSEvent) -> Bool {
        let now = all.firstIndex { $0.picked }
        switch e.keyCode {
        case 125, 126:
            let by = e.keyCode == 125 ? 1 : -1
            var i = (now ?? (by > 0 ? -1 : all.count)) + by
            while i >= 0, i < all.count, !["go.repo", "go.branch", "go.stash", "go.changes", "go.history"].contains(all[i].id) { i += by }
            guard i >= 0, i < all.count else {
                // On into the other tree, as if they were one.
                if let n = next(), (by > 0) == (n.frame.minY > frame.minY) { window?.makeFirstResponder(n.rows.page) }
                return true
            }
            App.shared.send(all[i].id, all[i].arg, in: id)
            rows.reveal(i)
        case 123, 124:
            guard let now, all[now].fold > 0, (all[now].fold == 1) == (e.keyCode == 123) else { return true }
            App.shared.send("side.fold", all[now].foldKey, in: id)
        case 36, 76:
            if let now, !all[now].twice.isEmpty { App.shared.send(all[now].twice, all[now].arg, in: id) }
        default: return false
        }
        return true
    }

    static func paint(_ s: SideRow, _ r: CGRect, _ c: CGContext) {
        let p = Look.now.paint, x0 = CGFloat(s.depth) * Island.Row.indent, mid = r.height / 2
        if s.fold > 0 {
            Pen.icon(s.fold == 1 ? "chevron.down" : "chevron.right", Island.Icon.small, p.dim, weight: .semibold, mid: CGPoint(x: x0 + Island.Row.arrow + 8, y: mid), in: c)
        }
        var end = r.width - Island.Row.count
        func number(_ t: String, _ color: CGColor) { end -= Pen.write(t, .number, color, x: end, y: 0, height: r.height, width: 80, right: true, in: c) + 6 }
        if s.kind == "section" {
            if s.count > 0 { number(s.count.formatted(), p.dim) }
            Pen.write(s.title, .caption, p.dim, x: Island.Row.icon + 2, y: 0, height: r.height, width: end - Island.Row.icon - 2, in: c)
            return
        }
        // What is wrong stands at the very edge, then numbers.
        if s.warn {
            Pen.icon("exclamationmark.triangle", Island.Icon.row, p.error, mid: CGPoint(x: end - 6, y: mid), in: c)
            end -= 20
        }
        if s.busy {
            Pen.icon("ellipsis", Island.Icon.row, p.dim, mid: CGPoint(x: end - 6, y: mid), in: c)
            end -= 20
        } else if s.count > 0 { number(s.count.formatted(), p.dim) }
        if s.behind > 0 { number("↓\(s.behind)", p.dim) }
        if s.ahead > 0 { number("↑\(s.ahead)", p.dim) }
        if s.over + s.under > 0 {
            number([s.over > 0 ? "+\(s.over)" : "", s.under > 0 ? "−\(s.under)" : ""].filter { !$0.isEmpty }.joined(separator: " "), p.accent)
            Pen.icon("pin", Island.Icon.small, p.accent, mid: CGPoint(x: end - 1, y: mid), in: c)
            end -= 14
        }
        // Branches have no arrow, so their icons stand where arrows do.
        let flat = s.kind != "repo", box = flat ? Island.Row.arrow + 8 : Island.Row.icon + Island.Row.iconBox / 2
        let tint = s.kind == "repo" && !s.dim && p.hasFacets ? p.facet(Int(s.color)) : s.kind == "all" || (s.picked && !p.hasFacets) || s.icon == "checkmark" ? p.accent : p.dim
        let icon = s.kind == "folder" ? "" : s.icon
        if !icon.isEmpty { Pen.icon(icon, Island.Icon.row, tint, mid: CGPoint(x: x0 + box, y: mid), in: c) }
        let x = x0 + (flat ? Island.Row.icon + 6 : Island.Row.label)
        let w = Pen.write(s.title, s.strong ? .rowStrong : .row, s.dim ? p.dim : p.text, x: x, y: 0, height: r.height, width: end - x, in: c)
        if !s.detail.isEmpty, end - x - w > 40 { Pen.write(s.detail, .small, p.dim, x: x + w + 8, y: 0, height: r.height, width: end - x - w - 8, in: c) }
    }
}

extension SideRow {
    /// The same thing before and after a change.
    var nameOf: String { "\(kind) \(kind == "section" || kind == "folder" ? foldKey : id + " " + arg)" }
    @MainActor var says: (String, String) {
        var more = [detail]
        if count > 0 { more.append(L("{} changed", String(count))) }
        if ahead > 0 { more.append(L("{} to push", String(ahead))) }
        if behind > 0 { more.append(L("{} to pull", String(behind))) }
        return (title, more.filter { !$0.isEmpty }.joined(separator: ", "))
    }
}
