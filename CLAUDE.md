# Dendrolith

A Git client for the Mac. Repositories inside repositories and speed are what it is for.

## Parts

- `core/dendrolith-git` — asks the `git` program and reads what it says: status, log, graph, diffs, refs, blame, conflicts. `find.rs` finds the repositories of a folder and how they lie in one another.
- `core/dendrolith-lang` — colours of code; it and `core/languages` come from Visionaire.
- `core/dendrolith-app` — the Crux app: `model.rs`, commands (`menu.txt` lists them, `run.rs` goes from place to place, `deeds.rs` changes something), `jobs.rs` (the steps of git a deed is made of), `page.rs` (the rows of the right panel), `state.rs` (what a window shows). No files, no threads: it asks for them as effects.
- `core/dendrolith-runtime` — does the effects: git in threads, steps one after another, watching the disk.
- `core/dendrolith-ffi` — what Swift sees (UniFFI).
- `macos` — the shell in AppKit. `Window` holds `Side`, `ListPanel` and `Content`; `Rows` draws only the rows on the screen, `PageView` the page. `Asking.swift` is the program as git starts it to ask for a password. Settings are SwiftUI.
- `macos/Sources/Islands` — sizes, colours, type and times of the look. It is made elsewhere and never edited here; no number of the look is written by hand.

A command goes from a menu, a key or the palette through `App.send(id, arg)` to `run.rs`. What comes back is a list of `Act`; `App.run` does them and draws once. Small things are in `WindowState`; long lists are asked for by their rows when a stamp says that they are others.

## Work

```sh
macos/build-core.sh && macos/b.sh     # core, then shell; --release and -c release for speed
macos/test.sh [part …]                # the program tries itself; parts are in Scenario.swift
macos/test.sh perf                    # numbers; needs the release build
cd core && cargo test --workspace     # with real git in folders of their own
macos/bundle.sh [--release]           # target/Dendrolith.app
macos/package.sh                      # target/dist/Dendrolith-<version>.dmg
```

- `test.sh` makes repositories of its own (`made.sh`, `big.py` for perf) with settings, a git config and remotes of their own, never takes the focus, and answers no dialog: a question nobody waited for is a failure. Never try anything on a real repository.
- Pictures are in `$DENDROLITH_TMP/pictures`. Look at them after a change of the look.
- `DENDROLITH_LANGUAGE=ru macos/test.sh`, then `grep "NO WORD"` in `out.txt` of the parts. `core/dendrolith-app/strings/words.py` prints what lacks a translation and what nobody asks for; it should print nothing.
- `cargo clippy --workspace --all-targets -- -D warnings` in `core` before a push.

## Rules

- Losing work is the one thing that must not happen. What throws something away can be undone (`Back` in `app.rs`) or asks first; a step that relies on something says so in `expects`.
- What concerns several repositories goes from the innermost up when it commits or pushes, and from the outermost down when it switches or pulls.
- A keystroke, a scroll, the next file or commit: 8 ms at most in the middle of the numbers of `test.sh perf`. Measure before and after a change in `state.rs`, `page.rs`, `Rows.swift`, `PageView.swift`.
- The main thread never waits for git. An answer has a token: a late one is thrown away.
- Paths go to git as they are (`GIT_LITERAL_PATHSPECS`), and many of them through its input, not as arguments.
- In a measurement ask for one row, not for all: 10,000 through the FFI take 27 ms.
- Text on the screen is English in the code, `L("…")` in Swift and `t("…")` in Rust; Russian is in `core/dendrolith-app/strings/ru.json`, plurals as `one|few|many`.
- A closure given to a system API that calls it on another thread is `@Sendable`, or the program falls.
