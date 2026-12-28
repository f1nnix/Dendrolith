# Dendrolith

A Git client for the Mac. Tower 2 is the measure of what it can do; repositories inside repositories and speed are what it is for.

## Parts

- `core/dendrolith-git` — asks the `git` program and reads what it says: status, log, graph, diffs, refs, blame, conflicts. `find.rs` finds the repositories of a folder and how they lie in one another.
- `core/dendrolith-lang` — colours of code; it and `core/languages` come from Visionaire.
- `core/dendrolith-app` — the Crux app: `model.rs`, commands (`menu.txt` lists them, `run.rs` goes from place to place, `deeds.rs` changes something), `jobs.rs` (the steps of git a deed is made of), `page.rs` (the rows of the right panel), `state.rs` (what a window shows). No files, no threads: it asks for them as effects.
- `core/dendrolith-runtime` — does the effects: git in threads, steps one after another, watching the disk.
- `core/dendrolith-ffi` — what Swift sees (UniFFI).
- `macos` — the shell in AppKit. `Window` holds `Side`, `ListPanel` and `Content`; `Rows` draws only the rows on the screen, `PageView` the page. `Asking.swift` is the program as git starts it to ask for a password. Settings are SwiftUI.
- `macos/Sources/Islands` — a copy of `../islands`; it is changed there, not here.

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

## Rules

- Losing work is the one thing that must not happen. What throws something away can be undone (`Back` in `app.rs`) or asks first; a step that relies on something says so in `expects`.
- What concerns several repositories goes from the innermost up when it commits or pushes, and from the outermost down when it switches or pulls.
- A keystroke, a scroll, the next file or commit: 8 ms at most in the middle of the numbers of `test.sh perf`. Measure before and after a change in `state.rs`, `page.rs`, `Rows.swift`, `PageView.swift`.
- The main thread never waits for git. An answer has a token: a late one is thrown away.
- Paths go to git as they are (`GIT_LITERAL_PATHSPECS`), and many of them through its input, not as arguments.
- In a measurement ask for one row, not for all: 10,000 through the FFI take 27 ms.
- Text on the screen is English in the code, `L("…")` in Swift and `t("…")` in Rust; Russian is in `core/dendrolith-app/strings/ru.json`, plurals as `one|few|many`.
- A closure given to a system API that calls it on another thread is `@Sendable`, or the program falls.

## Releases

- Pushes to `main` are tested, built and signed by GitHub Actions; a tag `v<version>` is also notarized and released (`macos/package.sh`, `.github/workflows/ci.yml`). Before the tests of a push are green, no tag.
- The app in the image is the one that went through `test.sh`, in English and in Russian. Its pictures and reports are in the run's `Dendrolith-tests`.
- The five secrets for it are named at the top of `ci.yml`. The user puts them in with `macos/set-secrets.sh`, in a terminal of their own.
- To release: set `version` in `core/Cargo.toml`, `cargo check` in `core` so that `Cargo.lock` has it too, commit, push, then `git tag v<version> && git push origin v<version>`.
- `cargo clippy --workspace --all-targets -- -D warnings` in `core` before a push.

## Look

The interface follows Islands, the look shared by our programs: `../islands`. Before any change in how something looks or moves, read `../islands/SKILL.md` and the parts of its guide the change touches.

- Sizes, colours, type and times come from its tokens (the Swift package `Islands`, `tokens.css` or `resolved.json`); none is written by hand.
- The theme at the start is Facets.
- A screen is ready when pictures of the running program, light and dark, pass `../islands/guide/checklist.md`.
- What this program does its own way:
  - The list begins in the middle between `listMin` and `listMax`: names of commits are long.
  - The toast stands in the middle of the page, not of the window, where it would lie on the button that commits.
  - A repository has a facet as its colour, the same in the sidebar, the list, the history and over the message.
  - The icon's cut is `macos/Icon/cut.py`: a trunk that parts, and a branch of it that parts again, so its seams meet in two points.
