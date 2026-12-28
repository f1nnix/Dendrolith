import AppKit
import Islands
import SwiftUI

/// Questions, panels and sheets.
@MainActor final class Dialogs: NSObject {
    /// Tests answer by themselves instead of a person.
    var answers: [(String, UInt32)] = [], paths: [String] = [], words: [(String, ([Slot]) -> [String]?)] = []
    /// Tests that look at a sheet let it come.
    var shows = false
    private(set) var asked: [String] = []
    private(set) var sheet: NSWindow?
    let model = SettingsModel()

    // MARK: questions

    func ask(_ w: NSWindow?, _ title: String, _ text: String, _ buttons: [String], _ danger: UInt32?, _ done: @escaping (UInt32) -> Void) {
        asked.append(title)
        if let i = answers.firstIndex(where: { SelfTest.fits(title, $0.0) }) { return done(answers.remove(at: i).1) }
        if App.shared.tested {
            SelfTest.check(false, "a question nobody waited for", title + " " + text)
            return done(UInt32(buttons.count - 1))
        }
        let a = NSAlert()
        a.messageText = title
        a.informativeText = text
        for (i, b) in buttons.enumerated() {
            let x = a.addButton(withTitle: b)
            if danger == UInt32(i) { x.hasDestructiveAction = true }
            if i == buttons.count - 1, i > 0 { x.keyEquivalent = "\u{1b}" }
        }
        let answer = { (r: NSApplication.ModalResponse) in
            let n = r.rawValue - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
            done(UInt32(n >= 0 && n < buttons.count ? n : buttons.count - 1))
        }
        if let w, w.attachedSheet == nil { a.beginSheetModal(for: w, completionHandler: answer) } else { answer(a.runModal()) }
    }

    func open(_ w: NSWindow?, _ title: String, _ files: Bool, _ done: @escaping (String?) -> Void) {
        if App.shared.tested { return done(paths.isEmpty ? nil : paths.removeFirst()) }
        let p = NSOpenPanel()
        p.canChooseDirectories = !files
        p.canChooseFiles = files
        p.canCreateDirectories = true
        p.message = title
        let answer = { (r: NSApplication.ModalResponse) in done(r == .OK ? p.url?.path : nil) }
        if let w, w.attachedSheet == nil { p.beginSheetModal(for: w, completionHandler: answer) } else { p.begin(completionHandler: answer) }
    }

    func save(_ w: NSWindow?, _ name: String, _ done: @escaping (String?) -> Void) {
        if App.shared.tested { return done(paths.isEmpty ? nil : paths.removeFirst()) }
        let p = NSSavePanel()
        p.nameFieldStringValue = name
        p.isExtensionHidden = false
        let answer = { (r: NSApplication.ModalResponse) in done(r == .OK ? p.url?.path : nil) }
        if let w, w.attachedSheet == nil { p.beginSheetModal(for: w, completionHandler: answer) } else { p.begin(completionHandler: answer) }
    }

    func form(_ w: NSWindow?, _ title: String, _ slots: [Slot], _ button: String, _ done: @escaping ([String]?) -> Void) {
        asked.append(title)
        if let i = words.firstIndex(where: { SelfTest.fits(title, $0.0) }) { return done(words.remove(at: i).1(slots)) }
        if App.shared.tested, !shows {
            SelfTest.check(false, "a form nobody waited for", title)
            return done(nil)
        }
        var once = false
        show(w, CGSize(width: Island.Window.sheetWidth * 0.62, height: 0), FormView(title: title, slots: slots, verb: button) { v in
            guard !once else { return }
            once = true
            self.close()
            done(v)
        })
    }

    // MARK: sheets

    /// A sheet in the program's own colours; without a height it is as high as what is in it.
    private func show<V: View>(_ on: NSWindow?, _ size: CGSize, _ v: V) {
        let host = NSHostingController(rootView: Themed { v }.frame(width: size.width, height: size.height > 0 ? size.height : nil))
        host.sizingOptions = size.height > 0 ? [] : [.preferredContentSize]
        let w = NSWindow(contentViewController: host)
        w.styleMask = [.titled, .fullSizeContentView]
        w.titleVisibility = .hidden
        w.titlebarAppearsTransparent = true
        w.isReleasedWhenClosed = false
        if size.height > 0 { w.setContentSize(size) }
        close()
        sheet = w
        if App.shared.tested { return w.orderBack(nil) }
        if let on, on.attachedSheet == nil { on.beginSheet(w) } else {
            w.center()
            w.makeKeyAndOrderFront(nil)
        }
    }

    func close() {
        guard let s = sheet else { return }
        sheet = nil
        if let p = s.sheetParent { p.endSheet(s) } else { s.close() }
    }

    func settings(_ on: NSWindow?, page: SettingsView.Page = .look) {
        model.read()
        show(on, CGSize(width: Island.Window.sheetWidth, height: Island.Window.sheetHeight), SettingsView(model: model, page: page) { self.close() })
    }
}

/// SwiftUI on the theme's colours.
struct Themed<V: View>: View {
    @ViewBuilder var content: V
    @State private var turn = 0

    var body: some View {
        let _ = turn
        let t = Look.now.theme
        content
            .environment(\.island, t)
            .tint(t.color(\.accent))
            .foregroundStyle(t.color(\.text))
            .font(Island.Text.row.font)
            .background(t.color(\.background))
            .onReceive(NotificationCenter.default.publisher(for: Look.changed)) { _ in turn += 1 }
    }
}

/// A few things a command needs to know. Return does it, Escape gives it up.
struct FormView: View {
    var title: String, slots: [Slot], verb: String, done: ([String]?) -> Void
    @State private var values: [String]
    @FocusState private var focus: Int?
    @Environment(\.island) private var theme

    init(title: String, slots: [Slot], verb: String, done: @escaping ([String]?) -> Void) {
        (self.title, self.slots, self.verb, self.done) = (title, slots, verb, done)
        _values = State(initialValue: slots.map(\.value))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(title).font(Island.Text.head3.font)
            ForEach(slots.indices, id: \.self) { slot($0) }
            HStack {
                Spacer()
                Button(L("Cancel")) { done(nil) }.keyboardShortcut(.cancelAction)
                Button(verb) { done(values) }.keyboardShortcut(.defaultAction).buttonStyle(.borderedProminent)
            }
            .padding(.top, 4)
        }
        .padding(20)
        .onAppear { focus = slots.firstIndex { ["text", "long"].contains($0.kind) } }
    }

    @ViewBuilder private func slot(_ i: Int) -> some View {
        let s = slots[i]
        switch s.kind {
        case "check": Toggle(s.name, isOn: Binding(get: { values[i] == "true" }, set: { values[i] = String($0) }))
        case "choice":
            named(s.name) {
                Picker(s.name, selection: $values[i]) { ForEach(s.options, id: \.self) { Text($0).tag($0) } }.labelsHidden()
            }
        case "long":
            named(s.name) {
                TextEditor(text: $values[i])
                    .font(Island.Text.row.font)
                    .scrollContentBackground(.hidden)
                    .padding(6)
                    .frame(height: 130)
                    .background(theme.color(\.row), in: .rect(cornerRadius: Island.Radius.control, style: .continuous))
                    .focused($focus, equals: i)
                    .accessibilityLabel(s.name)
            }
        case "folder":
            named(s.name) {
                HStack(spacing: 8) {
                    field(i)
                    Button(L("Choose…")) {
                        let p = NSOpenPanel()
                        p.canChooseDirectories = true
                        p.canChooseFiles = false
                        p.canCreateDirectories = true
                        if !values[i].isEmpty { p.directoryURL = URL(fileURLWithPath: (values[i] as NSString).expandingTildeInPath) }
                        if p.runModal() == .OK, let u = p.url { values[i] = u.path }
                    }
                }
            }
        default: named(s.name) { field(i) }
        }
    }
    private func field(_ i: Int) -> some View {
        TextField(slots[i].name, text: $values[i], prompt: Text(slots[i].hint))
            .textFieldStyle(.plain)
            .padding(.horizontal, 8)
            .frame(height: Island.Button.height)
            .background(theme.color(\.row), in: .rect(cornerRadius: Island.Radius.control, style: .continuous))
            .focused($focus, equals: i)
            .accessibilityLabel(slots[i].name)
    }
    private func named<V: View>(_ name: String, @ViewBuilder _ v: () -> V) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(name).font(Island.Text.small.font).foregroundStyle(theme.color(\.dim)).accessibilityHidden(true)
            v()
        }
    }
}

// MARK: settings

/// The core's settings for SwiftUI. A change goes to the core and comes back.
@MainActor @Observable final class SettingsModel {
    private(set) var all: [String: Any] = [:]
    @ObservationIgnored private var stamp: UInt64 = .max

    func read() {
        let core = App.shared.core!, s = core.settingsStamp()
        guard s != stamp else { return }
        stamp = s
        all = (try? JSONSerialization.jsonObject(with: Data(core.settings().utf8))) as? [String: Any] ?? [:]
    }
    func set(_ k: String, _ v: Any) {
        guard let d = try? JSONSerialization.data(withJSONObject: v, options: .fragmentsAllowed) else { return }
        App.shared.send("set.\(k)", String(decoding: d, as: UTF8.self), in: App.shared.front?.id ?? 0)
    }
    func bool(_ k: String) -> Binding<Bool> { Binding(get: { self.all[k] as? Bool ?? false }, set: { self.set(k, $0) }) }
    func text(_ k: String) -> Binding<String> { Binding(get: { self.all[k] as? String ?? "" }, set: { self.set(k, $0) }) }
    func int(_ k: String) -> Binding<Int> { Binding(get: { self.all[k] as? Int ?? 0 }, set: { self.set(k, $0) }) }
}

struct SettingsView: View {
    enum Page: String, CaseIterable, Identifiable {
        case look, git, programs
        var id: String { rawValue }
        @MainActor var title: String {
            switch self {
            case .look: L("Look")
            case .git: "Git"
            case .programs: L("Programs")
            }
        }
        var icon: String {
            switch self {
            case .look: "paintpalette"
            case .git: "arrow.triangle.branch"
            case .programs: "macwindow"
            }
        }
    }
    @Bindable var model: SettingsModel
    @State var page: Page
    var close: () -> Void
    @Environment(\.island) private var theme

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 2) {
                ForEach(Page.allCases) { p in
                    Button { page = p } label: {
                        HStack(spacing: 6) {
                            Image(systemName: p.icon).font(.system(size: Island.Icon.row))
                            Text(p.title)
                        }
                        .foregroundStyle(theme.color(page == p ? \.text : \.dim))
                        .padding(.horizontal, 9)
                        .frame(height: Island.Row.height)
                        .islandRow(picked: page == p)
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(page == p ? .isSelected : [])
                }
                Spacer(minLength: 0)
                Button(L("Close"), systemImage: "xmark", action: close).buttonStyle(.island).keyboardShortcut(.cancelAction)
            }
            .padding(10)
            Rectangle().fill(theme.color(\.line)).frame(height: Island.Stroke.line)
            Group {
                switch page {
                case .look: LookPage(model: model)
                case .git: GitPage(model: model)
                case .programs: ProgramsPage(model: model)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .transition(.opacity)
            .id(page)
        }
        .animation(.islandFade, value: page)
    }
}

/// A form on the theme's own colours.
private struct Sheeted<V: View>: View {
    @ViewBuilder var content: V
    @Environment(\.island) private var theme
    var body: some View {
        Form { Group { content }.listRowBackground(theme.color(\.fill)) }
            .formStyle(.grouped)
            .scrollContentBackground(.hidden)
            .contentMargins(.top, 14, for: .scrollContent)
    }
}

private struct Note: View {
    var text: String
    init(_ t: String) { text = t }
    @Environment(\.island) private var theme
    var body: some View { Text(text).font(Island.Text.small.font).foregroundStyle(theme.color(\.dim)) }
}

private struct LookPage: View {
    @Bindable var model: SettingsModel
    var body: some View {
        Sheeted {
            Section {
                Picker(L("Appearance"), selection: model.text("look")) {
                    Text(L("As in the system")).tag("system")
                    Text(L("Light")).tag("light")
                    Text(L("Dark")).tag("dark")
                }
                .pickerStyle(.segmented)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 116), spacing: 10)], spacing: 10) {
                    ForEach(Island.Theme.all) { t in Swatch(theme: t, isOn: model.all["theme"] as? String == t.id) { model.set("theme", t.id) } }
                }
                .padding(.vertical, 4)
                Picker(L("Motion"), selection: model.text("motion")) {
                    Text(L("Always")).tag("always")
                    Text(L("As in the system")).tag("system")
                    Text(L("Off")).tag("off")
                }
            }
            Section(L("Changes")) {
                Stepper(value: model.int("context"), in: 0...50) { LabeledContent(L("Lines around a change"), value: "\(model.all["context"] as? Int ?? 3)") }
                Stepper(value: model.int("tab"), in: 1...16) { LabeledContent(L("Width of a tab"), value: "\(model.all["tab"] as? Int ?? 4)") }
                Toggle(L("Hide changes of blanks"), isOn: model.bool("blank"))
            }
            Section(L("Sidebar")) {
                Toggle(isOn: model.bool("group")) {
                    Text(L("Branches in folders"))
                    Note(L("By the slashes in their names."))
                }
            }
        }
    }
}

private struct GitPage: View {
    @Bindable var model: SettingsModel
    var body: some View {
        Sheeted {
            Section {
                Picker(L("Fetch by itself"), selection: model.int("fetch")) {
                    Text(L("Never")).tag(0)
                    ForEach([5, 15, 30, 60], id: \.self) { Text(L("Every {} minutes", String($0))).tag($0) }
                }
                Toggle(L("Forget branches that are gone at the remote"), isOn: model.bool("prune"))
                Toggle(L("Fetch and push tags"), isOn: model.bool("tags"))
            }
            Section(L("Pull")) {
                Toggle(isOn: model.bool("rebase")) {
                    Text(L("Rebase instead of merging"))
                    Note(L("Your own commits go on top of the new ones."))
                }
                Toggle(L("Put changes aside and bring them back"), isOn: model.bool("autostash"))
            }
            Section(L("Submodules")) {
                Toggle(L("Follow their parent when it is pulled or switched"), isOn: model.bool("follow"))
                Toggle(isOn: model.bool("pointers")) {
                    Text(L("Take the pointer into parents"))
                    Note(L("A commit in a submodule is committed in every parent too."))
                }
            }
        }
    }
}

private struct ProgramsPage: View {
    @Bindable var model: SettingsModel
    var body: some View {
        Sheeted {
            Section {
                Picker(L("Editor"), selection: model.text("editor")) {
                    Text(L("As in the system")).tag("")
                    Divider()
                    ForEach(known(Programs.editors, "editor"), id: \.self) { Text($0).tag($0) }
                }
                Picker(L("Terminal"), selection: model.text("terminal")) {
                    ForEach(known(Programs.terminals, "terminal"), id: \.self) { Text($0).tag($0) }
                }
            }
        }
    }
    private func known(_ all: [String], _ k: String) -> [String] {
        let now = model.all[k] as? String ?? ""
        return now.isEmpty || all.contains(now) ? all : all + [now]
    }
}

/// A small window in the colours of a theme.
private struct Swatch: View {
    var theme: Island.Theme, isOn: Bool, pick: () -> Void
    @Environment(\.colorScheme) private var scheme
    @Environment(\.island) private var now

    var body: some View {
        let c = theme.colors(dark: scheme == .dark)
        Button(action: pick) {
            VStack(spacing: 5) {
                VStack(alignment: .leading, spacing: 4) {
                    Capsule().fill(c.text.color).frame(width: 34, height: 4)
                    Capsule().fill(c.dim.color).frame(width: 52, height: 3)
                    Capsule().fill(c.accent.color).frame(width: 24, height: 3)
                }
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(c.host.color, in: .rect(cornerRadius: Island.Radius.item, style: .continuous))
                .padding(6)
                .background(c.background.color, in: .rect(cornerRadius: Island.Radius.floating, style: .continuous))
                .overlay { RoundedRectangle(cornerRadius: Island.Radius.floating, style: .continuous).strokeBorder(isOn ? now.color(\.accent) : now.color(\.line), lineWidth: isOn ? Island.Stroke.picked : Island.Stroke.line) }
                Text(theme.name).font(Island.Text.small.font).foregroundStyle(now.color(isOn ? \.text : \.dim))
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(theme.name)
        .accessibilityAddTraits(isOn ? .isSelected : [])
        .animation(.islandShade, value: isOn)
    }
}
