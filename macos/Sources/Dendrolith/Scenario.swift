import AppKit
import Islands

/// What a person does with the program, part by part. The repositories are
/// made by `made.sh`: orchard, in it the submodule seeds with a submodule
/// soil, and almanac, which nobody there knows.
@MainActor enum Scenario {
    typealias T = SelfTest

    static var root: String { T.env["DENDROLITH_FOLDER"]! + "/work/orchard" }
    static var seeds: String { root + "/libs/seeds" }
    static var soil: String { seeds + "/vendor/soil" }
    static var almanac: String { root + "/tools/almanac" }

    static var s: WindowState { T.w.state }
    static var side: SidePanel { T.w.side }
    static var list: ListPanel { T.w.list }
    static var draft: DraftView { T.w.list.draft }
    static var page: PageView { T.w.content.page }

    static let parts: [(String, () async -> Void)] = [
        ("opening", opening), ("staging", staging), ("lines", lines), ("commits", commits), ("nested", nested), ("pins", pins), ("history", history), ("rewriting", rewriting),
        ("branches", branches), ("conflicts", conflicts), ("remotes", remotes), ("stashes", stashes), ("palette", palette), ("keys", keys), ("menus", menus), ("windows", windows),
        ("sizes", sizes), ("settings", settings), ("forms", forms), ("looks", looks), ("reader", reader), ("asking", asking),
    ]

    static func all(only: String?) async {
        if let only { T.check(parts.contains { $0.0 == only }, "there is a part \(only)") }
        for (n, f) in parts where only == nil || only == n {
            T.note(n)
            let t = Date()
            await size(1180, 760)
            if n != "opening" { await open() }
            await f()
            T.note("  \(Int(Date().timeIntervalSince(t) * 1000)) ms")
        }
    }

    // MARK: helpers

    @discardableResult static func git(_ dir: String, _ args: String...) -> String {
        let p = Process(), out = Pipe()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/env")
        p.arguments = ["git", "-C", dir] + args
        p.standardOutput = out
        p.standardError = FileHandle.nullDevice
        try? p.run()
        let d = out.fileHandleForReading.readDataToEndOfFile()
        p.waitUntilExit()
        return String(decoding: d, as: UTF8.self).trimmingCharacters(in: .newlines)
    }
    /// A form with a word in its first field, and all boxes on.
    static func filled(_ s: [Slot], _ word: String, on: Bool = false) -> [String] {
        let first = s.firstIndex { $0.kind == "text" }
        return s.enumerated().map { $0 == first ? word : on && $1.kind == "check" ? "true" : $1.value }
    }
    static func write(_ path: String, _ text: String) { try? text.write(toFile: path, atomically: true, encoding: .utf8) }
    static func read(_ path: String) -> String { (try? String(contentsOfFile: path, encoding: .utf8)) ?? "" }

    static func open(_ p: String? = nil) async {
        T.app.run(T.core.open(window: T.w.id, path: p ?? root))
        await T.idle()
    }
    static func does(_ id: String, _ arg: String = "") async { await T.command(id, arg); await T.idle() }
    static func size(_ w: CGFloat, _ h: CGFloat) async {
        T.w.window.setFrame(NSRect(x: 40, y: 40, width: w, height: h), display: true)
        await T.settle(20)
    }
    static func picture(_ n: String) async { await T.calm(); T.shot(n) }

    static var files: [FileRow] { T.core.files(id: s.id, from: 0, to: s.listLen) }
    static var log: [LogRow] { T.core.log(id: s.id, from: 0, to: s.listLen) }
    static func file(_ name: String) -> Int { files.firstIndex { $0.name == name && !$0.head } ?? -1 }
    static func commit(_ subject: String) -> Int { log.firstIndex { $0.subject == subject } ?? -1 }
    static func letters() -> String { files.map { $0.head ? $0.name + ":" : "\($0.letter)\($0.check)" }.joined(separator: " ") }

    /// Presses a row of the sidebar that has this name.
    static func go(_ name: String, clicks: Int = 1) async {
        for t in [side.repos, side.places] {
            if let i = t.all.firstIndex(where: { $0.title == name && $0.kind != "section" }) ?? t.all.firstIndex(where: { $0.title == name }) { await T.press(t.rows, i, clicks: clicks); return await T.idle() }
        }
        T.check(false, "\(name) is in the sidebar", (side.repos.all + side.places.all).map(\.title).joined(separator: ", "))
    }
    static func row(_ name: String) -> SideRow? { (side.repos.all + side.places.all).first { $0.title == name } }

    static var lined: [RowView] { T.core.page(id: s.id, from: 0, to: 1e9).rows }
    /// In the window: a row of the page, some way from its left edge, or from the right one.
    static func at(_ i: Int, x: CGFloat) -> NSPoint {
        let r = lined[i], head = page.head.isHidden ? 0 : page.head.frame.height, y = head + CGFloat(r.top) + CGFloat(r.height) / 2
        let b = page.scroll.contentView.bounds
        if y < b.minY + 40 || y > b.maxY - 20 { page.scroll.contentView.scroll(to: CGPoint(x: b.minX, y: max(min(y - b.height / 2, page.sheet.frame.height - b.height), 0))) }
        return page.sheet.convert(NSPoint(x: page.scroll.contentView.bounds.minX + (x < 0 ? page.bounds.width + x : x), y: y), to: nil)
    }
    /// Presses a word in a row of the page.
    static func word(_ w: String, in i: Int) async {
        _ = at(i, x: 200)
        guard let z = page.words(i).first(where: { $0.title == L(w) }) else { return T.check(false, "\(w) is there", page.words(i).map(\.title).joined(separator: ", ")) }
        await T.press(at(i, x: z.rect.midX))
        await T.idle()
    }
    static func change(_ sign: String, _ text: String) -> Int { lined.firstIndex { $0.sign == sign && $0.text.contains(text) } ?? -1 }

    // MARK: opening

    static func opening() async {
        T.equal(s.place, "welcome", "nothing is open at first")
        await picture("welcome")
        await open()
        T.equal(s.title, "orchard", "it is open")
        T.equal(side.repos.all.map(\.title), [L("All Repositories"), "orchard", "seeds", "soil", "almanac"], "all repositories are found")
        T.equal(side.repos.all.map(\.depth), [0, 0, 1, 2, 1], "each in its parent")
        T.equal(side.repos.all.map(\.count), [6, 3, 1, 1, 1], "and how much is changed")
        T.equal(letters(), "M1 M0 N0", "files of the first one")
        await T.wait { page.state?.there == true }
        T.check(change("+", "pears") >= 0, "the first file is shown")
        await picture("changes")
        await go("soil")
        T.equal(s.title, "soil", "into the innermost one")
        T.equal(files.map(\.name), ["soil.rs"], "with its own files")
        // A folder inside goes there, in the same window.
        await open(almanac)
        T.equal(T.app.windows.count, 1, "no other window")
        T.equal(s.title, "almanac", "but another place")
        await T.key("cmd+[")
        T.equal(s.title, "soil", "back")
        await T.key("cmd+]")
        T.equal(s.title, "almanac", "and forth")
        await T.key("alt+cmd+left")
        T.equal(s.title, "orchard", "to the parent")
        // Something comes from outside.
        write(root + "/src/new.rs", "fn new() {}\n")
        await T.wait { list.rows.count == 4 }
        T.equal(list.rows.count, 4, "a new file is seen by itself")
        write(soil + "/more.txt", "more\n")
        await T.wait { row("soil")?.count == 2 }
        T.equal(row("soil")?.count, 2, "in a submodule of a submodule too")
    }

    // MARK: staging

    static func staging() async {
        T.equal(letters(), "M1 M0 N0", "at the start")
        await T.press(list.rows, file("harvest.rs"), x: 24)
        await T.idle()
        T.equal(letters(), "M1 M1 N0", "a click on the box stages")
        T.check(git(root, "diff", "--cached", "--name-only").contains("src/harvest.rs"), "git thinks so too")
        await T.press(list.rows, file("season.rs"))
        T.equal(file("season.rs"), files.firstIndex { $0.picked }, "a click on the name only picks")
        await T.key("space")
        await T.idle()
        T.equal(letters(), "M1 M1 A1", "Space stages")
        await T.key("up", 2)
        T.equal(files.firstIndex { $0.picked }, 0, "arrows go")
        await T.key("shift+down")
        T.equal(files.filter(\.picked).count, 2, "with Shift there are more")
        await T.key("space")
        await T.idle()
        T.equal(letters(), "M0 M0 A1", "all that is picked is taken out")
        await T.key("cmd+a")
        T.equal(files.filter(\.picked).count, 3, "everything is picked")
        await T.key("alt+cmd+s")
        await T.idle()
        T.equal(letters(), "M1 M1 A1", "all staged")
        await T.key("alt+shift+cmd+s")
        await T.idle()
        T.equal(letters(), "M0 M0 N0", "none staged")
        // Discarding asks, and can be undone.
        await T.press(list.rows, file("harvest.rs"))
        let before = read(root + "/src/harvest.rs")
        T.app.dialogs.answers = [("Discard", 1)]
        await T.key("cmd+backspace")
        await T.idle()
        T.equal(read(root + "/src/harvest.rs"), before, "no is no")
        T.app.dialogs.answers = [("Discard", 0)]
        await T.key("cmd+backspace")
        await T.idle()
        T.check(read(root + "/src/harvest.rs") != before, "yes is yes")
        T.equal(list.rows.count, 2, "it is no longer in the list")
        await T.key("alt+cmd+z")
        await T.idle()
        T.equal(read(root + "/src/harvest.rs"), before, "it came back")
        // The field over the list.
        await T.key("cmd+f")
        await T.type("seas")
        T.equal(files.map(\.name), ["season.rs"], "only what was asked for")
        await picture("filter")
        await T.key("esc")
        T.equal(list.rows.count, 3, "all again")
        T.check(T.w.window.firstResponder === list.rows.page, "the list has the keys")
    }

    static func lines() async {
        await T.press(list.rows, file("harvest.rs"))
        await T.idle()
        T.equal(lined.filter { $0.kind == "place" }.count, 2, "two places are changed")
        await word("Stage", in: lined.firstIndex { $0.kind == "place" }!)
        T.check(git(root, "diff", "--cached").contains("One of the old ones"), "one place is staged")
        T.check(!git(root, "diff", "--cached").contains("iter().map"), "the other isn't")
        T.equal(files[file("harvest.rs")].check, 2, "staged in part")
        // Some lines of it, with the pointer.
        let a = change("-", "let mut sum"), b = change("-", "for tree")
        T.check(a >= 0 && b == a + 1, "lines follow")
        await T.press(at(a, x: 200), [at(b, x: 220)])
        T.equal([Int(s.page.from), Int(s.page.to)], [a, b + 1], "two lines are chosen")
        await picture("lines")
        await word("Stage Lines", in: lined[..<a].lastIndex { $0.kind == "place" }!)
        let d = git(root, "diff", "--cached")
        T.check(d.contains("-        let mut sum") && !d.contains("-            sum += tree"), "only these are staged")
        await T.key("esc", in: T.w.window)
        // Of a file git doesn't know yet too.
        await T.press(list.rows, file("season.rs"))
        await T.idle()
        let n = change("+", "Summer")
        await T.press(at(n, x: 200))
        await word("Stage Lines", in: lined[..<n].lastIndex { $0.kind == "place" }!)
        T.equal(git(root, "show", ":src/season.rs"), "    Summer,", "a line of a new file")
        // Folding.
        let rows = s.page.rows
        await T.press(at(lined.firstIndex { $0.kind == "file" }!, x: 60))
        T.check(s.page.rows < rows, "a file is folded")
        await T.press(at(lined.firstIndex { $0.kind == "file" }!, x: 60))
        T.equal(s.page.rows, rows, "and unfolded")
        await T.key("cmd+a")
        await T.key("cmd+c")
        T.check(T.app.board.string(forType: .string)?.contains("pub enum Season") == true, "copied", T.app.board.string(forType: .string) ?? "nothing")
    }

    // MARK: committing

    static func commits() async {
        T.check(!draft.button.isEnabled, "nothing to say, nothing to commit")
        await T.click(draft.subject.input)
        await T.type("Pears in week 13")
        T.check(draft.button.isEnabled, "now it can be")
        await T.key("tab")
        await T.type("They ripen late.")
        await picture("message")
        await T.key("cmd+return")
        await T.idle()
        T.equal(git(root, "log", "-1", "--format=%s|%b"), "Pears in week 13|They ripen late.", "it is committed")
        T.equal(draft.subject.text, "", "the field is free")
        T.equal(letters(), "M0 N0", "what wasn't staged is still there")
        T.equal(row("orchard")?.ahead, 2, "two are only here")
        await T.key("alt+cmd+z")
        await T.idle()
        T.equal(git(root, "log", "-1", "--format=%s"), "A basket holds only so much", "undone")
        T.equal(letters(), "M1 M0 N0", "staged as before")
        T.equal(draft.subject.text, "Pears in week 13", "and the words are back")
        // Into the last one.
        await does("commit.amend")
        T.equal(draft.subject.text, "Pears in week 13", "own words stay")
        await T.key("cmd+return")
        await T.idle()
        T.equal(git(root, "log", "-1", "--format=%s"), "Pears in week 13", "the last one is another now")
        T.equal(git(root, "rev-list", "--count", "HEAD"), git(root, "rev-list", "--count", "HEAD@{1}"), "not one more")
        // Without anything staged all of it goes.
        await T.click(draft.subject.input)
        await T.type("Seasons")
        T.check(s.draft.ready, "it can be, with nothing staged", s.draft.hint)
        T.equal(draft.button.text, L("Commit All…"), "it says so")
        T.app.dialogs.answers = [("Nothing is staged", 0)]
        await T.click(draft.button)
        await T.idle()
        T.equal(list.rows.count, 0, "everything is in")
        T.equal(list.state?.empty.isEmpty, false, "it says there is nothing")
        await picture("clean")
    }

    /// One message goes to repositories inside each other, from the inside out.
    static func nested() async {
        await go(L("All Repositories"))
        T.equal(files.filter(\.head).map(\.name), ["orchard", "seeds", "soil", "almanac"], "files of all, each under its own")
        await does("file.stage-all")
        T.check(files.allSatisfy { $0.check == 1 }, "all staged", letters())
        if !s.draft.goes.contains(where: \.pointer) { await does("set.pointers") }
        await T.click(draft.subject.input)
        await T.type("Loam, rows and new moons")
        T.equal(s.draft.goes.map(\.name), ["soil", "seeds", "almanac", "orchard"], "from the inside out")
        await picture("nested")
        let before = [root, seeds, soil, almanac].map { git($0, "rev-parse", "HEAD") }
        await T.key("cmd+return")
        await T.idle()
        for d in [root, seeds, soil, almanac] { T.equal(git(d, "log", "-1", "--format=%s"), "Loam, rows and new moons", "committed in \((d as NSString).lastPathComponent)") }
        T.equal(git(root, "status", "--short"), "", "the parent has nothing left: the pointers went too")
        T.equal(git(root, "ls-tree", "HEAD", "libs/seeds").split(separator: " ")[2].prefix(40), git(seeds, "rev-parse", "HEAD").prefix(40), "the parent points at the new commit")
        T.equal(git(seeds, "ls-tree", "HEAD", "vendor/soil").split(separator: " ")[2].prefix(40), git(soil, "rev-parse", "HEAD").prefix(40), "so does the submodule at its own")
        T.equal(side.repos.all.map(\.count), [0, 0, 0, 0, 0], "nothing is changed anywhere")
        await T.key("cmd+2")
        await T.idle()
        T.equal(log.prefix(4).map(\.repo).sorted(), ["almanac", "orchard", "seeds", "soil"], "one history of all")
        await picture("nested-history")
        await T.key("alt+cmd+z")
        await T.idle()
        T.equal([root, seeds, soil, almanac].map { git($0, "rev-parse", "HEAD") }, before, "undone in all four")
    }

    /// A submodule isn't where its parent wants it.
    static func pins() async {
        await go("soil")
        await T.click(draft.subject.input)
        await T.type("Loam")
        T.app.dialogs.answers = [("Nothing is staged", 0)]
        await T.key("cmd+return")
        await T.idle()
        T.equal(row("soil")?.over, 1, "one over the pin")
        T.equal(s.notice.kind, "pin", "it says so")
        await picture("pin")
        await does(s.notice.buttons[0].id, s.notice.buttons[0].arg)
        T.check(git(seeds, "log", "-1", "--format=%s").contains("soil") || git(seeds, "diff", "--cached", "--name-only") == "vendor/soil", "the parent took it", git(seeds, "log", "-1", "--format=%s"))
        await does("git.undo")
        T.equal(row("soil")?.over, 1, "and gave it back")
        T.app.dialogs.answers = [("", 0)]
        await does("sub.pin", row("soil")!.arg)
        T.app.dialogs.answers = []
        T.equal(row("soil")?.over, 0, "back at the pin")
        // Without a branch commits are easily lost.
        git(soil, "checkout", "-q", "--detach", "HEAD~1")
        await does("view.refresh")
        T.equal(row("soil")?.under, 1, "one under the pin")
        await go("soil")
        T.equal(s.notice.kind.isEmpty, false, "it says so")
        await picture("loose")
        T.check(Menus.shared.context("repo", row("soil")!.arg, window: s.id)?.items.contains { $0.title == L("Get onto a Branch") } == true, "a way to a branch")
        // What was only cloned.
        git(root, "submodule", "deinit", "-f", "libs/seeds")
        await does("view.refresh")
        T.check(row("seeds")?.dim == true, "a submodule that isn't there is quiet")
        await does("sub.get")
        T.check(FileManager.default.fileExists(atPath: soil + "/soil.rs"), "it was got, with what is in it")
    }

    // MARK: history

    /// Where the texts of the rows on the screen begin, as they are drawn,
    /// when there is one line beside them.
    private static func edges() -> [CGFloat] {
        let r = list.rows
        guard let b = r.picture(2).representations.first as? NSBitmapImageRep else { return [] }
        // The rows have no ground of their own: as if they lay on white.
        func light(_ x: Int, _ y: Int) -> CGFloat {
            guard let c = b.colorAt(x: x, y: y)?.usingColorSpace(.deviceRGB) else { return 1 }
            return 1 - c.alphaComponent * (1 - c.brightnessComponent)
        }
        let from = Int(Island.Row.text + 9) * 2, up = r.scroll.contentView.bounds.minY
        return r.visible.dropLast().compactMap { i in
            let top = Int(r.y(i) - up + Island.Row.firstTop) * 2, ys = top..<top + Int(Island.Row.firstHeight) * 2
            return (from..<from + 120).first { x in ys.contains { abs(light(x, $0) - light(from, $0)) > 0.3 } }.map { CGFloat($0) / 2 }
        }
    }

    static func history() async {
        await T.key("cmd+2")
        await T.idle()
        T.equal(s.place, "history", "the history")
        T.equal(log[0].subject, "A basket holds only so much", "the last one is first")
        T.check(log[0].fresh && !log[2].fresh, "it isn't at the remote yet")
        T.check(log.contains { $0.lane > 0 }, "there are lanes")
        T.equal(log[0].chips.map(\.name), ["main"], "names stand at their commits")
        await picture("history")
        await T.key("down", 2)
        await T.idle()
        T.equal(s.page.head.title, log[2].subject, "arrows show the next one")
        await T.press(list.rows, commit("Cover the trees when it freezes"))
        await T.idle()
        T.check(s.page.head.body.contains("nights in April"), "all that it says")
        await T.press(list.rows, commit("How cold is too cold"), mods: .command)
        await T.idle()
        T.equal(log.filter(\.picked).count, 2, "two are picked")
        await T.press(list.rows, 0)
        await T.press(list.rows, 3, mods: .shift)
        T.equal(log.filter(\.picked).count, 4, "and a run of them")
        await T.key("cmd+f")
        await T.type("bruno")
        await T.idle()
        T.check(!log.isEmpty && log.allSatisfy { $0.author == "Bruno Hale" }, "found by the author")
        await picture("search")
        await T.key("esc")
        await T.idle()
        T.check(log.count > 15, "all again")
        // Only what was made on the branch itself.
        let every = log.count
        T.check(list.ownButton.isHidden == false && !list.ownButton.isOn, "a button for one branch")
        await T.press(list.rows, commit("Cover the trees when it freezes"))
        await T.idle()
        await T.click(list.ownButton)
        await T.idle()
        T.check(log.count < every && commit("How cold is too cold") < 0 && commit("Ladders for the tall trees") < 0, "what others brought is hidden", "\(log.count) of \(every)")
        T.check(log.allSatisfy { $0.lane == 0 && $0.segs.count <= 2 }, "one line")
        T.check(list.ownButton.isOn && s.of == "main", "it says of which branch", s.of)
        T.equal(s.page.head.title, "Merge branch 'feature/frost'", "the merge instead of what it brought")
        await picture("own")
        T.check(edges().count > 5 && edges().max()! - edges().min()! < 4, "texts begin under each other", "\(edges())")
        await T.key("alt+cmd+2")
        await T.idle()
        T.equal(log.count, every, "and all again")
        T.equal(s.page.head.title, "Merge branch 'feature/frost'", "the same one is picked")
        // One file, and who wrote its lines.
        await T.key("cmd+1")
        await T.idle()
        await T.press(list.rows, file("harvest.rs"))
        await T.idle()
        await T.key("alt+cmd+b")
        await T.idle()
        T.equal(s.page.head.kind, "blame", "who wrote what")
        T.check(lined.contains { $0.kind == "by" && $0.detail == "Ada Finch" }, "with names")
        await picture("blame")
        await T.key("alt+cmd+l")
        await T.idle()
        T.check(s.place == "history" && s.of.contains("harvest.rs"), "the history of one file", s.of)
        T.equal(log.count, 1, "it was changed once")
        T.check(list.ownButton.isHidden, "a file has no such button")
        await T.key("cmd+3")
        await T.idle()
        T.check(log.count > 5, "the reflog")
        await picture("reflog")
    }

    static func rewriting() async {
        await does("go.history")
        await T.press(list.rows, commit("Stop watering before picking"))
        await T.idle()
        // At a branch nobody else has.
        await does("file.stage-all")
        T.app.dialogs.words = [("", { filled($0, "try") })]
        await does("branch.new")
        T.equal(git(root, "branch", "--show-current"), "try", "a branch")
        for n in ["one", "two", "three"] {
            write(root + "/\(n).txt", n + "\n")
            git(root, "add", n + ".txt")
            git(root, "commit", "-q", "-m", n)
        }
        await does("view.refresh")
        await does("go.history")
        func names() -> [String] { git(root, "log", "-4", "--format=%s").components(separatedBy: "\n") }
        T.equal(names(), ["three", "two", "one", "A basket holds only so much"], "three commits")
        await T.press(list.rows, commit("two"))
        await does("log.up")
        T.equal(names(), ["two", "three", "one", "A basket holds only so much"], "one moved up")
        await does("git.undo")
        T.equal(names(), ["three", "two", "one", "A basket holds only so much"], "and back")
        await T.press(list.rows, commit("two"))
        T.app.dialogs.words = [("Message", { _ in ["zwei"] })]
        await does("log.reword")
        T.equal(names(), ["three", "zwei", "one", "A basket holds only so much"], "another message")
        await T.press(list.rows, commit("zwei"))
        await T.idle()
        await does("log.squash")
        T.equal(git(root, "log", "-2", "--format=%s").components(separatedBy: "\n"), ["three", "one"], "two became one")
        await T.press(list.rows, commit("one"))
        T.app.dialogs.answers = [("", 0)]
        await does("log.drop")
        T.equal(names()[1], "A basket holds only so much", "one is dropped")
        await T.press(list.rows, commit("How cold is too cold"))
        await does("log.revert")
        T.check(s.notice.kind == "conflict" || names()[0].hasPrefix("Revert"), "reverted, or it asks", names()[0])
        await does("view.refresh")
        await picture("rewritten")
    }

    // MARK: branches

    static func branches() async {
        T.app.dialogs.words = [("New Branch", { filled($0, "feature/pears and plums") })]
        await T.key("cmd+b")
        await T.idle()
        T.equal(git(root, "branch", "--show-current"), "feature/pears-and-plums", "a new branch, blanks aren't in its name")
        T.equal(row("orchard")?.detail, "feature/pears-and-plums", "it is in the sidebar")
        await go("main", clicks: 2)
        T.equal(git(root, "branch", "--show-current"), "main", "two clicks switch")
        T.check(git(root, "status", "--short").contains("harvest.rs"), "the changes came along")
        await go("ladders")
        T.check(s.place == "history" && log[0].subject == "Ladders for the tall trees", "one click shows its history", s.place)
        await picture("branch")
        // Everything of a row's menu is there.
        let i = side.places.all.firstIndex { $0.title == "ladders" }!, m = Menus.shared.context("branch", side.places.all[i].arg, window: s.id)!
        T.check(m.items.count > 8, "a menu")
        await go(L("Tags"))
        T.check(row("v0.2") != nil, "tags unfold")
        T.app.dialogs.answers = [("Delete", 0)]
        await does("branch.delete", side.places.all.first { $0.title == "pears-and-plums" }!.arg)
        T.check(!git(root, "branch").contains("pears"), "deleted", git(root, "branch"))
        await T.key("alt+cmd+z")
        await T.idle()
        T.check(git(root, "branch").contains("pears"), "and back")
        // The same branch in all repositories at once.
        T.app.dialogs.words = [("", { filled($0, "spring", on: true) })]
        await does("branch.everywhere")
        T.equal([root, seeds, soil, almanac].map { git($0, "branch", "--show-current") }, ["spring", "spring", "spring", "spring"], "one branch in all four")
        await picture("everywhere")
    }

    static func conflicts() async {
        await does("file.stage-all")
        git(root, "commit", "-q", "-m", "Mine")
        git(root, "checkout", "-q", "-b", "other", "HEAD~1")
        write(root + "/src/harvest.rs", read(root + "/src/harvest.rs").replacingOccurrences(of: "let mut sum = 0;", with: "let mut sum: u32 = 0;"))
        git(root, "commit", "-q", "-am", "Theirs")
        git(root, "checkout", "-q", "main")
        await does("view.refresh")
        await does("branch.merge", side.repos.all[1].arg + " other")
        T.equal(s.notice.kind, "conflict", "they don't fit")
        T.check(row("orchard")?.warn == true, "the sidebar shows it")
        T.equal(files.first { $0.name == "harvest.rs" }?.letter, "U", "the file is marked")
        await T.press(list.rows, file("harvest.rs"))
        await T.idle()
        await picture("conflict")
        let c = lined.firstIndex { $0.kind == "clash-head" } ?? -1
        T.check(c >= 0, "both sides are shown")
        await word("Theirs", in: c)
        T.check(read(root + "/src/harvest.rs").contains("let mut sum: u32"), "theirs is taken")
        T.check(!read(root + "/src/harvest.rs").contains("<<<<"), "no marks are left")
        T.check(files.first { $0.name == "harvest.rs" }?.letter != "U", "it is solved", letters())
        await picture("solved")
        await T.key("cmd+return")
        await T.idle()
        T.equal(git(root, "log", "-1", "--format=%P").split(separator: " ").count, 2, "the merge is done")
        T.equal(s.notice.kind, "", "nothing is left to say")
        await does("git.undo")
        await does("branch.merge", side.repos.all[1].arg + " other")
        let stop = s.notice.buttons.first { $0.id.contains("abort") || $0.arg.contains("abort") || $0.title == L("Give Up") }
        T.check(stop != nil, "it can be given up", s.notice.buttons.map { "\($0.title) \($0.id) \($0.arg)" }.joined(separator: ", "))
        if let stop { T.app.dialogs.answers = [("", 0)]; await does(stop.id, stop.arg) }
        T.equal(s.notice.kind, "", "given up")
        T.app.dialogs.answers = []
    }

    // MARK: remotes

    static func remotes() async {
        T.equal([s.ahead, s.behind], [1, 1], "one here, one there")
        await T.calm()
        T.equal(T.w.content.tools.map(\.number), [0, 1, 1, 0, 0], "the buttons say it")
        await T.click(T.w.content.tools[1])
        await T.idle()
        T.equal([s.ahead, s.behind], [2, 0], "pulled, with a merge")
        T.check(git(root, "status", "--short").contains("harvest.rs"), "own changes are there")
        await T.key("shift+cmd+up")
        await T.idle()
        T.equal([s.ahead, s.behind], [0, 0], "pushed")
        T.equal(git(root, "rev-parse", "HEAD"), git(root, "ls-remote", "origin", "refs/heads/main").prefix(40).description, "the remote has it")
        T.check(!T.w.toast.text.isEmpty, "it says what was done", T.w.toast.text)
        await does("branch.publish")
        T.app.dialogs.answers = []
        // All at once.
        for d in [seeds, soil] { git(d, "commit", "-q", "-am", "More") }
        await go(L("All Repositories"))
        await does("view.refresh")
        T.equal(s.ahead, 2, "two wait")
        await T.click(T.w.content.tools[2])
        await T.idle()
        T.equal(s.ahead, 0, "all are pushed")
        T.equal(git(soil, "rev-parse", "HEAD"), git(soil, "ls-remote", "origin", "refs/heads/main").prefix(40).description, "the innermost too")
        // A remote that isn't there.
        await go("almanac")
        git(almanac, "remote", "add", "origin", T.env["DENDROLITH_FOLDER"]! + "/remotes/nowhere.git")
        await does("view.refresh")
        T.app.dialogs.answers = (0..<4).map { _ in ("", 1) }
        await T.command("repo.fetch")
        await T.wait { s.job == 0 && T.core.isIdle() }
        T.check(!T.app.dialogs.asked.isEmpty || !T.w.toast.text.isEmpty, "what went wrong is said")
        T.app.dialogs.answers = []
    }

    static func stashes() async {
        T.app.dialogs.words = [("Stash", { filled($0, "for later", on: true) })]
        await T.key("shift+cmd+h")
        await T.idle()
        T.equal(list.rows.count, 0, "everything is put aside")
        T.equal(s.stashes, 1, "one stash")
        await go("for later")
        T.check(s.place == "stash" || s.page.there, "it can be looked at", s.place)
        T.equal(list.rows.count, 1, "beside the others")
        T.equal(list.commit(0)?.subject, "for later", "by its name")
        T.check(list.rows.menuFor(0)?.items.contains { $0.title == L("Apply and Keep") } == true, "with its menu")
        await picture("stash")
        // A second one, and from one to the other.
        write(root + "/docs/plan.md", "Another plan\n")
        await T.idle()
        git(root, "stash", "push", "-q", "-m", "a second")
        await does("view.refresh")
        T.equal(list.rows.count, 2, "two of them")
        list.focus()
        await T.key("up")
        await T.idle()
        T.equal(list.commit(0)?.picked, true, "the newer one")
        T.equal(s.page.head.title, "On main: a second", "and what is in it")
        git(root, "stash", "drop", "-q")
        await does("view.refresh")
        await T.wait { s.place == "changes" }
        T.equal(s.place, "changes", "one that is gone isn't shown")
        await does("go.changes")
        await T.key("alt+shift+cmd+h")
        await T.idle()
        T.equal(list.rows.count, 3, "and is back")
        T.equal(s.stashes, 0, "none left")
    }

    // MARK: the palette

    static func palette() async {
        await T.key("cmd+k")
        T.equal(s.palette?.mode, "commands", "commands")
        await T.type("hist")
        await picture("palette")
        T.check(s.palette?.rows.contains { $0.id == "go.history" } == true, "found")
        await T.key("return")
        await T.idle()
        T.equal(s.place, "history", "done")
        T.check(s.palette == nil && T.w.palette.state == nil, "and gone")
        await T.key("cmd+k")
        await T.key("esc")
        T.check(s.palette == nil, "Escape closes it")
        T.check(T.w.window.firstResponder === list.rows.page, "the list has the keys again")
        await T.key("shift+cmd+b")
        T.check((s.palette?.rows.count ?? 0) >= 2, "branches", s.palette?.rows.map(\.title).joined(separator: ", ") ?? "")
        await T.type("ladd")
        await picture("palette-branches")
        // The plan is another there, so the changes don't simply come along.
        T.app.dialogs.answers = [("", 0)]
        await T.key("return")
        await T.idle()
        T.equal(git(root, "branch", "--show-current"), "feature/ladders", "switched")
        T.check(git(root, "stash", "list") != "", "what didn't fit is kept")
        T.equal(files.first { $0.name == "plan.md" }?.letter, "U", "and can be settled")
        await T.key("cmd+t")
        await T.type("harvest")
        await T.wait { s.palette?.rows.isEmpty == false }
        T.equal(s.palette?.rows.first?.title, "harvest.rs", "files")
        await T.press(NSPoint(x: 30, y: 30))
        T.check(s.palette == nil, "a click beside closes it")
        await T.key("shift+cmd+o")
        T.check(s.palette?.rows.contains { $0.title == "seeds" } == true, "repositories", s.palette?.rows.map(\.title).joined(separator: ", ") ?? "")
        await T.key("esc")
    }

    static func keys() async {
        list.focus()
        await T.key("tab")
        T.check((T.w.window.firstResponder as? NSTextView)?.delegate === draft.subject.input, "Tab: the message")
        await T.type("Pears")
        await T.key("shift+cmd+up")
        await T.idle()
        T.equal(s.behind, 1, "with words to pick, this key is theirs")
        T.equal((T.w.window.firstResponder as? NSTextView)?.selectedRange().length, 5, "and picks them")
        await T.key("backspace")
        await T.key("tab")
        T.check(T.w.window.firstResponder === draft.body, "then the description")
        await T.key("tab")
        T.check(T.w.window.firstResponder === page.sheet, "then the page")
        await T.key("tab")
        T.check(T.w.window.firstResponder === side.repos.rows.page, "then the sidebar")
        await T.key("down")
        await T.idle()
        T.equal(s.title, "seeds", "Down: the next repository")
        await T.key("left")
        T.check(row("soil") == nil, "Left folds")
        await T.key("right")
        T.check(row("soil") != nil, "Right unfolds")
        await T.key("up")
        await T.idle()
        T.equal(s.title, "orchard", "Up: the one before")
        await T.key("alt+cmd+down")
        await T.idle()
        T.equal(s.title, "seeds", "the same from anywhere")
        await T.key("cmd+0")
        await T.idle()
        T.check(s.all, "all")
        await T.key("ctrl+cmd+s")
        await T.calm()
        T.check(side.isHidden, "the sidebar goes")
        await T.key("ctrl+cmd+s")
        await T.calm()
        T.check(!side.isHidden, "and comes")
        // The page is read with the keys.
        await T.key("cmd+2")
        await T.idle()
        await T.press(list.rows, log.count - 1)
        await T.idle()
        await size(1180, 420)
        page.focus()
        await T.key("space")
        T.check(page.scroll.contentView.bounds.minY > 0, "Space goes on")
        await T.key("home")
        T.equal(page.scroll.contentView.bounds.minY, 0, "Home goes to the start")
        await T.key("left")
        T.check(T.w.window.firstResponder === list.rows.page, "Left goes to the list")
    }

    // MARK: menus, windows, looks

    static func menus() async {
        var seen: Set<String> = [], count = 0
        func walk(_ m: NSMenu, _ path: String) {
            m.delegate?.menuNeedsUpdate?(m)
            for i in m.items {
                if let sub = i.submenu { walk(sub, path + "/" + i.title); continue }
                guard !i.isSeparatorItem else { continue }
                count += 1
                // The system adds some of its own.
                guard i.target === Menus.shared else { continue }
                _ = Menus.shared.validateMenuItem(i)
                T.check(!i.title.isEmpty, "\(path) has a name")
                if !i.keyEquivalent.isEmpty {
                    let k = "\(i.keyEquivalentModifierMask.rawValue) \(i.keyEquivalent)"
                    T.check(seen.insert(k).inserted, "\(path)/\(i.title) has a key of its own", k)
                }
            }
        }
        walk(NSApp.mainMenu!, "")
        T.check(count > 100, "all commands are in the menus", String(count))
        for (k, a) in [("all", ""), ("repo", side.repos.all[1].arg), ("repo", side.repos.all[2].arg), ("repo", side.repos.all[4].arg), ("files", side.repos.all[1].arg)] { T.check(Menus.shared.context(k, a, window: s.id) != nil, "a menu for \(k) \(a)") }
        await does("go.history")
        T.check(list.rows.menuFor(0) != nil, "a menu for a commit")
        await does("go.changes")
        T.check(list.rows.menuFor(0) != nil, "a menu for a file")
        // Of every place in the sidebar.
        for r in ["origin", L("Tags")] { await go(r) }
        for (i, r) in side.places.all.enumerated() where !r.menu.isEmpty { T.check(side.places.rows.menuFor(i) != nil, "a menu for \(r.title)") }
        T.app.send("file.edit", in: s.id)
        await does("repo.reveal")
        T.check(T.app.opened.contains { $0.hasPrefix("reveal") }, "the Finder would show it")
        await does("log.copy")
    }

    static func windows() async {
        await T.key("alt+cmd+n")
        await T.settle(50)
        T.equal(T.app.windows.count, 2, "another window")
        let new = T.app.window(T.app.newest)!
        T.equal(new.state.place, "welcome", "with nothing in it")
        T.app.run(T.core.open(window: new.id, path: almanac))
        await T.idle()
        T.equal(new.state.title, "almanac", "an inner one, beside the first window")
        T.check(T.core.side(id: new.id).repos.contains { $0.title == "orchard" }, "and the parent is there")
        await T.settle(100)
        T.app.send("file.close", in: new.id)
        await T.settle(50)
        T.equal(T.app.windows.count, 1, "closed")
        T.equal(T.core.known().map(\.name), ["orchard"], "known once")
        T.app.send("file.close", in: T.w.id)
        await T.settle(50)
        T.equal(T.app.windows.count, 0, "no windows")
        T.app.send("file.new-window", in: 0)
        await T.calm()
        T.equal(T.app.windows.count, 1, "one again")
        await size(900, 640)
        await picture("known")
        // Many repositories in a folder that is none.
        await open(T.env["DENDROLITH_FOLDER"]! + "/work")
        T.check(side.repos.all.contains { $0.title == "orchard" }, "a folder of repositories")
        await picture("folder")
    }

    static func sizes() async {
        await size(1180, 760)
        await T.dragSplitter(T.all(Splitter.self).last { $0.isVertical && $0.superview is WindowController.Host }!, by: 60)
        T.check(abs(list.frame.width - 380) < 2, "the list is wider", "\(list.frame.width)")
        await size(700, 560)
        await T.calm()
        T.check(side.isHidden, "a narrow window has no sidebar")
        T.check(!T.w.isNarrow, "but both panels")
        await picture("smaller")
        await size(480, 560)
        await T.calm()
        T.check(T.w.isNarrow && T.w.content.isHidden, "a narrower one only the list")
        await picture("narrow")
        await T.press(list.rows, file("harvest.rs"))
        await T.calm()
        T.check(!T.w.content.isHidden && T.w.list.isHidden, "a file comes over it")
        await picture("narrow-page")
        await T.click(T.button("Back to the List")!)
        await T.calm()
        T.check(T.w.content.isHidden && !T.w.list.isHidden, "and goes")
        await does("go.history")
        await picture("narrow-history")
        await does("view.sidebar")
        await does("view.sidebar")
        await T.calm()
        await size(1600, 900)
        await picture("wide")
    }

    static func settings() async {
        for (n, p) in [("look", SettingsView.Page.look), ("git", .git), ("programs", .programs)] {
            T.app.dialogs.settings(nil, page: p)
            await T.settle(250)
            T.shot("settings-\(n)", T.app.dialogs.sheet)
        }
        T.app.dialogs.model.set("theme", "pine")
        await T.settle(50)
        T.equal(Look.now.theme.id, "pine", "another theme")
        T.app.dialogs.model.set("look", "light")
        await T.settle(100)
        T.check(!Look.now.paint.dark, "light")
        T.app.dialogs.close()
        await does("set.context", "0")
        T.equal(Look.now.prefs.context, 0, "lines around a change")
        await does("set.context", "3")
    }

    static func forms() async {
        T.app.dialogs.shows = true
        for (n, id, arg) in [("clone", "file.clone", ""), ("branch", "branch.new", ""), ("submodule", "sub.add", ""), ("stash", "stash.save", ""), ("everywhere", "branch.everywhere", ""), ("remote", "remote.add", "")] {
            await T.command(id, arg)
            await T.settle(250)
            T.check(T.app.dialogs.sheet != nil, "a form for \(id)")
            T.shot("form-\(n)", T.app.dialogs.sheet)
            T.app.dialogs.close()
        }
        T.app.dialogs.shows = false
    }

    static func looks() async {
        await size(1180, 760)
        await go(L("All Repositories"))
        await T.press(list.rows, file("harvest.rs"))
        await T.idle()
        T.app.pretendsKeys = true
        for t in ["facets", "pine"] {
            for l in ["light", "dark"] {
                T.app.dialogs.model.set("theme", t)
                T.app.dialogs.model.set("look", l)
                await does("go.changes")
                await picture("look-\(t)-\(l)")
                await does("go.history")
                await picture("look-\(t)-\(l)-history")
            }
        }
    }

    /// What VoiceOver finds.
    static func reader() async {
        T.equal(side.repos.rows.page.accessibilityChildren()?.count, 5, "repositories")
        T.equal(list.rows.page.accessibilityChildren()?.count, 3, "files")
        T.check((page.sheet.accessibilityChildren()?.count ?? 0) > 4, "lines")
        for b in T.all(Pressed.self) where !b.isHiddenOrHasHiddenAncestor { T.check(b.accessibilityLabel()?.isEmpty == false, "a button has a name") }
        let first = list.rows.page.accessibilityChildren()?.first as? NSAccessibilityElement
        T.equal(first?.accessibilityLabel(), "docs/plan.md", "with its path")
    }

    /// A remote that wants a password: git asks the program, the program asks the person.
    static func asking() async {
        let remotes = T.env["DENDROLITH_FOLDER"]! + "/remotes", port = 20000 + Int(getpid()) % 20000
        git(remotes + "/soil.git", "update-server-info")
        write(remotes + "/serve.py", """
        import base64, functools, http.server, sys
        class Door(http.server.SimpleHTTPRequestHandler):
            def do_GET(self):
                if self.headers.get('Authorization') == 'Basic ' + base64.b64encode(b'ada:pear').decode(): return super().do_GET()
                self.send_response(401); self.send_header('WWW-Authenticate', 'Basic realm="Orchard"'); self.send_header('Content-Length', '0'); self.end_headers()
        http.server.ThreadingHTTPServer(('127.0.0.1', int(sys.argv[1])), Door).serve_forever()
        """)
        let server = Process()
        server.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
        server.arguments = ["serve.py", String(port)]
        server.currentDirectoryURL = URL(fileURLWithPath: remotes)
        server.standardError = FileHandle.nullDevice
        try? server.run()
        defer { server.terminate() }
        await T.wait(6) { git(remotes, "ls-remote", "http://ada:pear@127.0.0.1:\(port)/soil.git") != "" }
        Surroundings.read()
        let to = T.env["DENDROLITH_FOLDER"]!
        func clone(_ name: String) async {
            T.app.dialogs.words = [("Clone", { _ in ["http://127.0.0.1:\(port)/soil.git", to, name, "false"] })]
            await T.command("file.clone")
            await T.settle(50)
            await T.wait(10) { s.job == 0 }
            await T.idle()
        }
        setenv("DENDROLITH_NAME", "ada", 1)
        setenv("DENDROLITH_PASSWORD", "plum", 1)
        T.app.dialogs.answers = [("didn't work", 0)]
        await clone("wrong")
        T.check(T.app.dialogs.answers.isEmpty, "a wrong password is told")
        setenv("DENDROLITH_PASSWORD", "pear", 1)
        await clone("right")
        T.check(read(to + "/right/soil.rs") != "", "the right one lets it in")
        T.equal(s.title, "right", "and it is open")
    }

    // MARK: speed

    /// A layer drawn twice in one frame waits for the first picture to be shown:
    /// that would be measured, and nobody is so quick.
    private static let frame = 17

    /// What a person does till it is drawn, in milliseconds.
    private static func took(_ body: () -> Void) -> Double {
        let t = CACurrentMediaTime()
        body()
        T.w.root.layoutSubtreeIfNeeded()
        T.w.window.displayIfNeeded()
        CATransaction.flush()
        return (CACurrentMediaTime() - t) * 1000
    }
    private static func say(_ name: String, _ t: [Double]) {
        let s = t.sorted()
        func f(_ x: Double) -> String { String(format: "%.2f", x) }
        T.note("  \(name.padding(toLength: 46, withPad: " ", startingAt: 0)) median \(f(s[s.count / 2])), 95% \(f(s[min(s.count * 95 / 100, s.count - 1)])), most \(f(s.last!)) ms")
    }
    private static func say(_ name: String, _ ms: Double) { T.note("  \(name.padding(toLength: 46, withPad: " ", startingAt: 0)) \(String(format: "%.1f", ms)) ms") }
    private static func until(_ name: String, _ f: () -> Bool, _ body: () -> Void) async {
        let t = CACurrentMediaTime()
        var still = took(body)
        while !f(), CACurrentMediaTime() - t < 8 {
            let a = CACurrentMediaTime()
            await T.settle(1)
            still = max(still, (CACurrentMediaTime() - a) * 1000 - 1)
        }
        if !f() { T.check(false, name) }
        say(name, (CACurrentMediaTime() - t) * 1000)
        if still > 16 { say("  the window stood still for", still) }
    }
    private static var memory: String {
        var i = task_vm_info_data_t(), n = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / 4)
        _ = withUnsafeMutablePointer(to: &i) { $0.withMemoryRebound(to: integer_t.self, capacity: Int(n)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &n) } }
        return "\(i.phys_footprint / 1_000_000) MB"
    }
    private static func scrolling(_ name: String, _ v: NSScrollView) async {
        let c = v.contentView, h = v.documentView!.frame.height - c.bounds.height
        func to(_ y: CGFloat) { c.scroll(to: NSPoint(x: 0, y: min(max(y, 0), h))); v.reflectScrolledClipView(c) }
        var t: [Double] = []
        to(h / 2)
        await T.settle(30)
        for _ in 0..<150 { t.append(took { to(c.bounds.minY + 40) }); await T.settle(frame) }
        say("\(name): scrolling by 40 points", t)
        t = []
        for _ in 0..<80 { t.append(took { to(c.bounds.minY + c.bounds.height) }); await T.settle(frame) }
        say("\(name): scrolling by a page", t)
        t = []
        for k in 0..<60 { t.append(took { to(h * CGFloat((k * 37) % 60) / 60) }); await T.settle(frame) }
        say("\(name): jumping anywhere", t)
        to(0)
        await T.settle(20)
    }

    static func perf(_ what: String) async {
        let big = T.env["DENDROLITH_FOLDER"]!
        var k = kinfo_proc(), n = MemoryLayout<kinfo_proc>.stride, mib = [CTL_KERN, KERN_PROC, KERN_PROC_PID, getpid()]
        sysctl(&mib, 4, &k, &n, nil, 0)
        let b = k.kp_proc.p_starttime
        T.note(what)
        say("from the start of the process to the window", (Date().timeIntervalSince1970 - Double(b.tv_sec) - Double(b.tv_usec) / 1e6) * 1000)
        await size(1180, 760)
        let tall = big + "/tall"
        // The copy is new to git: it would read all files once more.
        for d in [tall, big + "/wide"] where what != "perf-nested" || d != tall { git(d, "status") }
        func show(_ p: String) { T.app.run(T.core.open(window: T.w.id, path: p)) }
        switch what {
        case "perf-history":
            await until("60,000 commits: 10,000 changes are shown", { files.count > 9000 }) { show(tall) }
            await until("the history is shown", { s.place == "history" && s.listLen > 30 && !log.isEmpty }) { T.app.send("go.history", in: T.w.id) }
            await until("all of it is there", { s.listLen > 59_000 && !s.loading }) {}
            await scrolling("history", list.rows.scroll)
            var t: [Double] = []
            for _ in 0..<60 { let e = T.event("down", in: T.w.window); t.append(took { T.w.window.sendEvent(e) }); await T.settle(frame) }
            say("the next commit", t)
            let every = s.listLen
            await until("only what the branch did itself", { s.straight && s.listLen < every && s.listLen > 400 && !s.loading }) { T.app.send("view.own", in: T.w.id) }
            T.note("  \(s.listLen) commits")
            await until("and everything again", { !s.straight && s.listLen == every && !s.loading }) { T.app.send("view.own", in: T.w.id) }
            await until("a commit of 1,500 files", { s.page.rows > 10_000 }) { T.app.send("log.select", "1", in: T.w.id) }
            await scrolling("its changes", page.scroll)
            await until("30,000 commits with a word are found", { s.listLen < 30_000 && s.listLen > 1000 && !s.loading }) { T.app.send("log.search", "pears", in: T.w.id) }
            T.note("  \(s.listLen) commits")
        case "perf-changes":
            await until("10,000 changes are shown", { files.count > 9000 }) { show(tall) }
            await scrolling("changes", list.rows.scroll)
            var t: [Double] = []
            for _ in 0..<60 { let e = T.event("down", in: T.w.window); t.append(took { T.w.window.sendEvent(e) }); await T.settle(frame) }
            say("the next file", t)
            await T.idle()
            let long = files.firstIndex { $0.name == "long.rs" }!
            await T.press(list.rows, long, x: 200)
            await T.idle()
            await until("and unfolded", { s.page.rows > 50_000 }) { T.app.send("page.unfold-all", in: T.w.id) }
            await scrolling("its changes", page.scroll)
            draft.focus()
            t = []
            for c in String(repeating: "water the trees ", count: 6) { let e = T.event(c == " " ? "space" : String(c), in: T.w.window); t.append(took { T.w.window.sendEvent(e) }); await T.settle(frame) }
            say("a letter of the message", t)
            let one = "\(files[1].repo) \(files[1].path)"
            /// Only one row is asked for: all of them would be what is measured.
            func box(_ i: Int) -> UInt32 { T.core.files(id: s.id, from: UInt32(i), to: UInt32(i + 1)).first?.check ?? 9 }
            t = []
            for _ in 0..<6 { t.append(took { T.app.send("file.check", one, in: T.w.id) }); await T.idle() }
            say("a box is pressed", t)
            await until("till git has staged it and it is seen", { box(1) == 1 }) { T.app.send("file.check", one, in: T.w.id) }
            await T.idle()
            let last = Int(s.listLen) - 1
            await until("10,000 files are staged", { s.job == 0 && box(last) == 1 }) { T.app.send("file.stage-all", in: T.w.id) }
            await T.idle()
            await until("and unstaged", { s.job == 0 && box(last) == 0 }) { T.app.send("file.unstage-all", in: T.w.id) }
            await T.idle()
            await until("a file changed outside is seen", { files.contains { $0.name == "outside.rs" } }) { write(tall + "/outside.rs", "// new\n") }
        case "perf-nested":
            await until("121 repositories are found", { side.repos.all.count > 100 }) { show(big + "/wide") }
            await until("and what has changed in each", { side.repos.all.filter { $0.count > 0 }.count > 119 }) {}
            var t: [Double] = []
            for _ in 0..<60 { t.append(took { T.app.send("go.next", in: T.w.id) }); await T.settle(frame) }
            say("the next repository", t)
            await T.idle()
            await until("the changes of all", { files.count > 239 }) { T.app.send("go.all", in: T.w.id) }
            await until("the history of all", { s.place == "history" && s.listLen > 20_000 && !s.loading }) { T.app.send("go.history", in: T.w.id) }
            await scrolling("history of all", list.rows.scroll)
            T.app.send("go.changes", in: T.w.id)
            await T.idle()
            await until("all of them are staged", { s.job == 0 && files.allSatisfy { $0.check == 1 } }) { T.app.send("file.stage-all", in: T.w.id) }
            await T.idle()
            T.app.run(T.core.draft(window: T.w.id, subject: "Tomorrow", body: ""))
            await until("one message is committed in 120 repositories", { files.isEmpty && s.job == 0 }) { T.app.send("commit.now", in: T.w.id) }
        default: T.check(false, "there is a measurement \(what)")
        }
        await T.idle()
        T.note("  memory \(memory)")
    }
}
