import AppKit
import Islands

/// The third panel: tools in its bar, and under it what has changed.
final class ContentPanel: Area {
    private let id: UInt32
    private let grip = Grip()
    private let back: BarButton, stop: BarButton
    private let says = Label(.small, \.dim)
    let tools: [BarButton]
    private var fetch: BarButton { tools[0] }
    private var pull: BarButton { tools[1] }
    private var push: BarButton { tools[2] }
    private var branch: BarButton { tools[3] }
    private var stash: BarButton { tools[4] }
    let page: PageView
    private(set) var state: WindowState?
    /// In a narrow window the list goes away while one looks at a file.
    var alone = false { didSet { if alone != oldValue { needsLayout = true } } }
    var lead: CGFloat = Island.Button.edge { didSet { if lead != oldValue { needsLayout = true } } }

    init(_ id: UInt32) {
        self.id = id
        page = PageView(id)
        func menu(_ b: BarButton) {}
        back = BarButton("chevron.left", L("Back to the List")) { App.shared.window(id)?.deeper(false) }
        stop = BarButton("xmark", L("Stop"), size: Island.Icon.small) { App.shared.send("git.stop", in: id) }
        // The same button is for one repository and for all.
        func all(_ one: String, _ many: String) -> () -> Void { { App.shared.send(App.shared.window(id)?.state.all == true ? many : one, in: id) } }
        tools = [
            BarButton("arrow.trianglehead.2.clockwise", L("Fetch"), all("repo.fetch", "all.fetch")),
            BarButton("arrow.down", L("Pull"), all("repo.pull", "all.pull")),
            BarButton("arrow.up", L("Push"), all("repo.push", "all.push")),
            BarButton("arrow.triangle.branch", L("Branch")),
            BarButton("tray", L("Stash…")) { App.shared.send("stash.save", in: id) },
        ]
        super.init()
        layer?.masksToBounds = true
        for v in [page, grip, back, says, stop] + tools as [NSView] { addSubview(v) }
        branch.opensMenu = true
        branch.press = { [weak self] in
            guard let self else { return }
            let one: [(String, String)] = [("Switch to Branch…", "palette.branches"), ("New Branch…", "branch.new"), ("", ""), ("Merge into Current…", "palette.merge"), ("Rebase Current onto…", "palette.rebase"), ("", ""), ("Rename…", "branch.rename"), ("Delete…", "branch.delete")]
            let m = Menus.shared.menu((self.state?.all == true ? [] : one + [("", "")]) + [("Same Branch in All…", "branch.everywhere")], window: id)
            m.popUp(positioning: nil, at: NSPoint(x: 0, y: self.branch.bounds.height + 4), in: self.branch)
        }
        for t in tools { t.sized = { [weak self] in Motion.move { self?.place() } } }
        says.setAccessibilityIdentifier("job")
        says.lineBreakMode = .byTruncatingMiddle
    }
    required init?(coder: NSCoder) { fatalError() }

    func show(_ s: WindowState, animated: Bool) {
        let old = state
        state = s
        pull.number = Int(s.behind)
        push.number = Int(s.ahead)
        stash.number = Int(s.stashes)
        for t in [fetch, pull, push] { t.isEnabled = s.remote }
        stash.isEnabled = s.changes > 0
        branch.toolTip = s.branch.isEmpty ? L("Branch") : s.branch
        fetch.toolTip = L(s.all ? "Fetch in All" : "Fetch")
        pull.toolTip = L(s.all ? "Pull in All" : "Pull")
        push.toolTip = L(s.all ? "Push in All" : "Push")
        let words = s.job == 0 ? "" : s.jobSays.isEmpty ? s.jobTitle : "\(s.jobTitle): \(s.jobSays)"
        says.say(words, fades: (old?.job ?? 0) != s.job)
        stop.isHidden = s.job == 0
        page.show(s.page, animated: animated)
        if old?.job != s.job || old?.jobSays != s.jobSays { Motion.still { self.place() } }
    }

    override func layout() { super.layout(); place() }
    private func place() {
        let w = bounds.width, by = Island.Window.barTop, h = Island.Button.height
        grip.frame = CGRect(x: 0, y: 0, width: w, height: Island.Window.bar)
        var x = w - Island.Button.edge
        for t in tools.reversed() {
            x -= t.wide
            t.frame = CGRect(x: x, y: by, width: t.wide, height: h)
            x -= Island.Button.step - Island.Button.width
        }
        back.isHidden = !alone
        back.frame = CGRect(x: lead, y: by, width: Island.Button.width, height: h)
        let from = alone ? lead + Island.Button.step + 4 : Island.Page.blockX, sh = says.intrinsicContentSize.height
        let own = min(says.wide, max(x - from - Island.Button.step - 8, 0))
        says.frame = CGRect(x: from, y: by + ((h - sh) / 2).rounded(), width: own, height: sh)
        stop.frame = CGRect(x: from + own + 2, y: by, width: Island.Button.width, height: h)
        page.frame = CGRect(x: 0, y: Island.Window.bar, width: w, height: max(bounds.height - Island.Window.bar, 0))
    }
}

/// What a window shows before a folder is chosen.
final class WelcomeView: Area {
    private let id: UInt32
    private let grip = Grip(), title = Label(.welcome, \.text, "Dendrolith"), text = Label(.button, \.dim), open: MainButton, clone: WordButton, new: WordButton
    let rows = Rows(takesKeys: true)
    private var known: [KnownRow] = []
    private var picked = 0

    init(_ id: UInt32) {
        self.id = id
        open = MainButton(L("Open…")) { App.shared.send("file.open", in: id) }
        clone = WordButton(L("Clone…")) { App.shared.send("file.clone", in: id) }
        new = WordButton(L("New Repository…")) { App.shared.send("file.create", in: id) }
        super.init()
        for v in [grip, title, text, open, clone, new, rows] as [NSView] { addSubview(v) }
        title.alignment = .center
        text.alignment = .center
        text.font = .systemFont(ofSize: Island.Text.button.size)
        text.stringValue = L("A repository, or a folder with many of them")
        rows.rowHeight = Island.Row.tall
        rows.inset = Island.Row.inset
        rows.name = { [weak self] i in self?.known[i].path ?? "" }
        rows.mark = { [weak self] i in self?.known[i].hashValue ?? 0 }
        rows.isPicked = { [weak self] i in i == self?.picked && self?.rows.page.window?.firstResponder === self?.rows.page }
        rows.says = { [weak self] i in self.map { ($0.known[i].name, $0.known[i].dir) } ?? ("", "") }
        rows.press = { [weak self] i, _, _ in if let self { App.shared.send("file.open-path", self.known[i].path, in: id) } }
        rows.menuFor = { [weak self] i in
            guard let self, let i else { return nil }
            let m = NSMenu(), p = self.known[i].path
            m.addItem(Menus.shared.item(L("Open in New Window")) { App.shared.send("file.new-window", in: id); App.shared.send("file.open-path", p, in: App.shared.newest) })
            m.addItem(Menus.shared.item(L("Show in Finder")) { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: p)]) })
            m.addItem(.separator())
            m.addItem(Menus.shared.item(L("Forget"), "known.forget", p, window: id))
            return m
        }
        rows.key = { [weak self] e in
            guard let self, !self.known.isEmpty else { return false }
            switch e.keyCode {
            case 125, 126:
                self.picked = min(max(self.picked + (e.keyCode == 125 ? 1 : -1), 0), self.known.count - 1)
                self.rows.pick()
                self.rows.reveal(self.picked)
            case 36, 76: App.shared.send("file.open-path", self.known[self.picked].path, in: id)
            default: return false
            }
            return true
        }
        rows.paint = { [weak self] i, r, c in
            guard let self, i < self.known.count else { return }
            let k = self.known[i], p = Look.now.paint, w = r.width - Island.Row.text * 2
            Pen.write(k.name, .rowStrong, p.text, x: Island.Row.text, y: Island.Row.firstTop, height: Island.Row.firstHeight, width: w, in: c)
            Pen.write(k.dir, .small, p.dim, x: Island.Row.text, y: Island.Row.secondTop, height: Island.Row.secondHeight, width: w, middle: true, in: c)
        }
    }
    required init?(coder: NSCoder) { fatalError() }

    func show(animated: Bool) {
        let new = App.shared.core.known()
        guard new != known else { return }
        known = new
        picked = min(picked, max(known.count - 1, 0))
        rows.show(known.count, animated: animated)
        needsLayout = true
    }
    func focus() { window?.makeFirstResponder(rows.page); rows.pick() }

    override func layout() {
        super.layout()
        let b = bounds, w = min(Island.Find.fieldMax, b.width - Island.Page.side * 2)
        grip.frame = CGRect(x: 0, y: 0, width: b.width, height: Island.Window.bar)
        let th = title.intrinsicContentSize.height, lh = text.intrinsicContentSize.height, head = th + 6 + lh + Island.Page.above2 + MainButton.tall
        let list = min(rows.height, max(b.height - head - Island.Page.above1 - Island.Page.top * 2, 0))
        var y = max(((b.height - head - (list > 0 ? list + Island.Page.above1 : 0)) / 2).rounded(), Island.Window.bar)
        let x = ((b.width - w) / 2).rounded()
        title.frame = CGRect(x: x, y: y, width: w, height: th)
        y += th + 6
        text.frame = CGRect(x: x, y: y, width: w, height: lh)
        y += lh + Island.Page.above2
        let all = open.wide + 8 + clone.frame.width + new.frame.width
        var bx = ((b.width - all) / 2).rounded()
        open.frame = CGRect(x: bx, y: y, width: open.wide, height: MainButton.tall)
        bx += open.wide + 8
        for v in [clone, new] { v.setFrameOrigin(CGPoint(x: bx, y: y + ((MainButton.tall - v.frame.height) / 2).rounded())); bx += v.frame.width }
        y += MainButton.tall + Island.Page.above1
        rows.frame = CGRect(x: x, y: y, width: w, height: list)
    }
}
