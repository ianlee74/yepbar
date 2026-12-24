# Yepbar branding

Chosen by the user on 2026-12-24.

- **Name:** Yepbar. Say "yep" from the taskbar or menu bar.
- **Suggested id:** `yepbar` (repo, package, binary)
- **Logo:** a tick sitting on a bar

## Files

- `yepbar-app.svg`: app icon, 256 px
- `yepbar-tray-dark-taskbar.svg`, `yepbar-tray-light-taskbar.svg`: Windows tray, 16 px grid
- `yepbar-menubar-template.svg`: single-colour macOS menu bar icon
- `badges/`: counts 1-9 and 9+, plus running, stopped, done and unknown, at 16 and 32 px. Use the matching size; do not scale one to the other.
- `drafts/`: rejected concepts, all name checks, and the scripts that generate the SVGs

## Colours

| Use | Colour | Badge symbol |
|---|---|---|
| Waiting, and the app icon mark | `#ffb21f` | Count, 1-9 or 9+ |
| Running | `#4cc6ff` | Play triangle |
| Stopped | `#ff4040` | Cross |
| Done | `#5fd38d` | Tick |
| Unknown | `#8a8fa8` | Question mark |
| App icon background | `#1d2233` | |
| Tray mark on a dark taskbar | `#ffffff` | |
| Tray mark on a light taskbar, and badge ink | `#1f2328` | |

Rules:

- Never show status by colour alone; always include the badge symbol.
- Dark taskbar: coloured badge, dark symbol. Light taskbar: dark badge, coloured symbol. Amber, blue and green have under 2:1 contrast on `#f3f3f3`.
- The tick is the logo, not a status. The plain icon means nothing is waiting; only the badge says something is.

## Clash checks for Yepbar (2026-12-24)

| Where | Result |
|---|---|
| npm, crates.io | No package with this name |
| winget | No match (a control search worked) |
| GitHub | No repository with this name; no account named `yepbar` |
| .com, .dev | No registration record |
| Web search | No product found |
| Trademarks | Web search only, inconclusive. The nearest marks it returned were APPSBAR and YEPDESK. |

This is not legal clearance. USPTO and EUIPO were not searched directly; do that before launch. App stores were not searched directly either. Nothing has been registered or reserved.
