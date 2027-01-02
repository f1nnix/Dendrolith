<p align="center">
  <img src="macos/Icon/branch.svg" width="128" height="128" alt="">
</p>

<h1 align="center">Dendrolith</h1>

<p align="center">A very fast Git client for the Mac, made for repositories inside repositories.</p>

<p align="center">
  <img src="docs/dendrolith.png" alt="A repository with two submodules and a nested repository on the left, the changes of all four in one list, and one message for all of them.">
</p>

- **All repositories in one window.** Open one, and its submodules, nested repositories and working copies are there as a tree. So are all the repositories of a folder.
- **One message, one commit in each.** What is staged is committed from the innermost repository up, and each parent gets the new commits of its submodules.
- **Submodules that aren't in the way.** Dendrolith says when one isn't where its parent wants it and gets it onto its branch before you commit. Pushing begins with the innermost.
- **This branch only.** ⌥⌘2 leaves in the history what was committed to the branch itself, and hides what merges brought.
- **60,000 commits in 0.3 s**, and the next one in 3 ms.
- **⌥⌘Z** takes back a commit, a merge, a deleted branch, a discarded change.
- **⌘K finds any command**, ⇧⌘O any repository.

## Install

Take the `.dmg` from the [releases](https://github.com/f1nnix/Dendrolith/releases): macOS 26 on Apple silicon, signed and notarized by Apple. To build it yourself you need Xcode, Rust and Git:

```sh
macos/bundle.sh --release
```

```sh
cp -R target/Dendrolith.app /Applications/
```
