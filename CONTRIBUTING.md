# Contributing to alkaline

Thank you for helping. Bug reports, reports from hardware we haven't tested and pull requests are all welcome.

## Reporting a problem

Open an [issue](https://github.com/Hansolox80/alkaline/issues/new/choose) with the version of alkaline, the version of
Windows and the hardware involved. Before you attach a report exported by the app, turn on its anonymous mode.

For security problems, follow [SECURITY.md](SECURITY.md) instead.

## Before you write code

For anything bigger than a small fix, open an issue first, so that we can agree on the approach.
[CLAUDE.md](CLAUDE.md) is the architecture guide: read its principles, conventions and Windows pitfalls.

## Setup

You need Windows 10 or 11, Node.js 22, Rust and the Visual Studio Build Tools (C++).

```powershell
npm ci
npx tauri dev
```

## Rules that are not negotiable

- **No made-up data.** A value that can't be read is shown as unavailable, with the reason.
- **Every change to Windows goes through `core::rollback`**, which records the original value first.
- **Offline by default.** The internet is used only after an explicit action of the person.
- **Tests never change the computer they run on.**
- **English in the repository, two languages in the app.** Every text a person sees goes into both `en` and `pt-BR`.

## Checks

Run all of them before you open a pull request. The same ones run automatically on every pull request.

```powershell
npx tsc --noEmit
npm test
npm run build
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Commits and pull requests

- Write in English. The title of a commit is a short sentence in the imperative that says what changes for the person who
  uses the app, such as "Fix the GPU limit on laptops".
- Keep a pull request to one subject, and say how you checked it and on which hardware.

By contributing, you agree that your work is released under the [MIT license](LICENSE).
