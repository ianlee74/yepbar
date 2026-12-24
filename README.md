# Yepbar

A small Windows taskbar app that tells you at once when an Azure DevOps pull request or pipeline approval is waiting on you, and lets you approve or complete it from there.

**Status:** in development, with no release yet. Every action has been tested against an imitation of Azure DevOps, not yet against a real organization.

- A count on the taskbar icon, and Windows notifications with buttons
- One list across organizations, projects and repositories
- Approve or complete a PR; approve or reject a pipeline approval. Each asks first, checks again, then sends one request
- No server, no telemetry

## What it contacts

| Host | Why |
|---|---|
| `dev.azure.com`, `vssps.dev.azure.com` | Azure DevOps, for the organizations you add |
| `app.vssps.visualstudio.com` | Listing your organizations when you add an account, if the Azure CLI is signed in |
| `github.com` and its download hosts | Update checks and updates. You can turn checks off |

If you sign in with the Azure CLI, that program contacts Microsoft itself. The installer downloads Microsoft's WebView2 if Windows doesn't have it.

## Signing in

Yepbar uses the Azure CLI (`az login`) or an access token per organization. Tokens stay in Windows Credential Manager. They never go into the settings file or the log.

An access token needs **Code: Read & write**, **Build: Read & execute**, **Pipeline Resources: Use** and **Identity: Read**. For a read-only account, Code and Build need only Read, and Pipeline Resources isn't needed.

## Where things are kept

| What | Where |
|---|---|
| Settings | `%APPDATA%\io.github.ianlee74.yepbar\settings.json` |
| What has been notified, and unfinished actions | `%LOCALAPPDATA%\io.github.ianlee74.yepbar\state.json` |
| Log: times, addresses without queries, result codes | `%LOCALAPPDATA%\io.github.ianlee74.yepbar\logs` |

Uninstalling leaves these in place unless you tick the box to delete them. Remove your accounts in Settings first if you also want their saved tokens gone.

## Working on it

See [CONTRIBUTING.md](CONTRIBUTING.md), the [specification](spec.md), the [Azure DevOps notes](azure-devops.md) and [how releases work](docs/releasing.md).

[MIT licensed](LICENSE).
