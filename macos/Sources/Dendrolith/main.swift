import AppKit

// Git starts the program itself when it needs a password.
if ProcessInfo.processInfo.environment["DENDROLITH_ASKS"] != nil { Asking.run() }

let app = NSApplication.shared
app.delegate = App.shared
app.setActivationPolicy(ProcessInfo.processInfo.environment["DENDROLITH_REPORT"] != nil ? .accessory : .regular)
app.run()
