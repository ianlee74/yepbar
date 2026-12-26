<div align="center">

<img src="branding/yepbar-app.svg" alt="" width="96">

# Yepbar

**Know the moment an Azure DevOps pull request or pipeline approval is waiting on you, and say yep from the Windows taskbar or the Mac menu bar.**

[![Latest release](https://img.shields.io/github/v/release/ianlee74/yepbar?label=release&color=ffb21f)](https://github.com/ianlee74/yepbar/releases)
[![MIT license](https://img.shields.io/badge/license-MIT-4cc6ff)](LICENSE)

[Website](https://ianlee74.github.io/yepbar/) · [Download](https://github.com/ianlee74/yepbar/releases) · [Report a problem](https://github.com/ianlee74/yepbar/issues)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/img/panel-dark.png">
  <img src="site/img/panel-light.png" width="390" alt="Yepbar's panel. Under Waiting on me: a production deployment with Approve and Reject buttons, and a pull request with an Approve button. Other pull requests are listed below.">
</picture>

</div>

> **Early days.** Every action has been tested against an imitation of Azure DevOps, not yet against a real organization. Make your first approval something small, and [say how it went](https://github.com/ianlee74/yepbar/issues).

## What it does

- **Tells you at once.** A count on the taskbar or menu bar icon, and notifications with buttons. Each item notifies once, not on every check.
- **Shows one list** across organizations, projects and repositories, with what waits on you first.
- **Lets you act from there.** Approve or complete a PR; approve or reject a pipeline approval.
- **Never acts by accident.** Each action asks first, checks Azure DevOps again, then sends one request. It never bypasses a branch policy.
- **Keeps to itself.** No server, no telemetry.

## Install

You need an Azure DevOps Services organization (`dev.azure.com`), and Windows 11 or macOS 12 or later.

### Windows

1. Download `Yepbar-Setup-<version>.exe` from [Releases](https://github.com/ianlee74/yepbar/releases) and run it. It doesn't need administrator rights.
2. The installer isn't code-signed yet, so SmartScreen may warn you. To check the file first, compare this with `SHA256SUMS.txt` from the same release:

   ```powershell
   Get-FileHash .\Yepbar-Setup-*.exe
   ```

3. Follow the setup steps: choose an organization, sign in, and pick the projects to watch.
4. Windows hides new icons behind the **^** on the taskbar. Drag Yepbar's tick out to keep the count in sight.

### Mac

1. Download `Yepbar-<version>-mac.dmg` from [Releases](https://github.com/ianlee74/yepbar/releases), open it, and drag Yepbar to Applications. One download covers Apple silicon and Intel. It joins a release up to a day after the Windows installer, and releases before it have none.
2. Open Yepbar, allow its notifications, and follow the setup steps. Its tick is in the menu bar.
3. To keep approval notifications on screen until you answer, choose the persistent style for Yepbar in System Settings, under Notifications.

Yepbar updates itself 5 minutes after it finds a new version, or sooner if you click **Update**. To stop that, turn off "Update automatically" in Settings, under About. Updates install only if they are signed with the project's key.

## Signing in

Yepbar uses the [Azure CLI](https://learn.microsoft.com/cli/azure/install-azure-cli) (`az login`) or an access token per organization. Tokens stay in Windows Credential Manager or the Mac's Keychain. They never go into the settings file or the log.

| Access token scope | To read and act | Read-only account |
|---|---|---|
| Code | Read & write | Read |
| Build | Read & execute | Read |
| Pipeline Resources | Use | Not needed |
| Identity | Read | Read |

## What it contacts

| Host | Why |
|---|---|
| `dev.azure.com`, `vssps.dev.azure.com` | Azure DevOps, for the organizations you add |
| `app.vssps.visualstudio.com` | Listing your organizations when you add an account, if the Azure CLI is signed in |
| `github.com` and its download hosts | Update checks and updates. You can turn checks off |

If you sign in with the Azure CLI, that program contacts Microsoft itself. The Windows installer downloads Microsoft's WebView2 if Windows doesn't have it.

## Where things are kept

| What | On Windows |
|---|---|
| Settings | `%APPDATA%\io.github.ianlee74.yepbar\settings.json` |
| What has been notified, and unfinished actions | `%LOCALAPPDATA%\io.github.ianlee74.yepbar\state.json` |
| Log: times, addresses without queries, result codes | `%LOCALAPPDATA%\io.github.ianlee74.yepbar\logs` |

On a Mac, the settings and state are in `~/Library/Application Support/io.github.ianlee74.yepbar`, and the log is in `~/Library/Logs/io.github.ianlee74.yepbar`.

Uninstalling on Windows leaves these in place unless you tick the box to delete them. On a Mac, delete them yourself. Remove your accounts in Settings first if you also want their saved tokens gone.

## What it doesn't do

- Azure DevOps Server, classic Release approvals and manual-validation tasks aren't supported.
- It doesn't comment on threads, set auto-complete, or cast any PR vote other than Approve.
- It doesn't watch GitHub yet. The core is built so that it can be added.

## Contributing

Bug reports, ideas and pull requests are welcome. To run it from source you need [Rust](https://rustup.rs) with the C++ build tools (on a Mac, the Xcode command line tools), Node 24 or newer, and pnpm:

```powershell
git clone https://github.com/ianlee74/yepbar
cd yepbar
pnpm install
pnpm dev
```

It is a [Tauri](https://tauri.app) app: the rules, network calls and secrets are in Rust, and the interface is React.

- [CONTRIBUTING.md](CONTRIBUTING.md): layout, tests and the rules that must hold
- [spec.md](spec.md) and [azure-devops.md](azure-devops.md): how it should behave, and the requests it makes
- [docs/releasing.md](docs/releasing.md): how releases work
- [SECURITY.md](SECURITY.md): report a vulnerability privately, not in an issue

## License

[MIT](LICENSE). Yepbar is an independent project, not affiliated with Microsoft.
