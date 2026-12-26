# Contributing

## Set up

Windows 11 or macOS, [Rust](https://rustup.rs) with the C++ build tools or the Xcode command line tools, Node 24 or newer, and pnpm.

```powershell
pnpm install
pnpm dev
```

If the path to your checkout is long, set `CARGO_TARGET_DIR` to a short folder such as `C:\tmp\yepbar`.

To work on the interface alone, run `pnpm --dir ui dev` and open http://localhost:5174. It uses made-up data. Add `#settings` for settings, `?first#settings` for the first run, or `?update` for the panel as a window with an update.

## Layout

| Folder | Holds |
|---|---|
| `crates/core` | Rules, polling, notifications to raise, and action safety. Nothing about Windows, macOS or Azure DevOps |
| `crates/azure-devops` | Sign-in, reads and the four writes |
| `app/src-tauri` | Tray, windows, notifications, secrets. What differs between Windows and macOS is in `src/toast` and `src/system` |
| `ui` | Panel, confirm dialog and settings, in React |
| `site` | The [website](https://ianlee74.github.io/yepbar/), plain HTML. A push to `main` publishes it. Its pictures are the interface with made-up data |

Another platform is another crate that implements `Provider` in `crates/core/src/provider.rs`.

## Tests

```powershell
pnpm test
```

**Tests never write to a real organization.** `crates/azure-devops/tests/common` imitates Azure DevOps and records every request.

`scripts/test-installed.ps1` installs a separate copy named "Yepbar Test" and checks notifications, the panel and actions against that imitation. Its first lines say how to build the copy.

## Rules that must hold

- One confirmed click sends at most one write. Never retry a write.
- Check again with a fresh sign-in before every write. Never trust the row on screen.
- A failed read never looks like an empty list.
- No token, title or comment goes into the log.
- Text from a platform is shown as text, never as HTML.

## Pull requests

Titles follow [Conventional Commits](https://www.conventionalcommits.org), because they decide the next version. See [docs/releasing.md](docs/releasing.md).
