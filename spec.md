# Yepbar: v1 specification

**Status:** built on 2026-12-24, not released. Not yet tried on a real organization.
**Name:** Yepbar, logo in `branding/`; "the app" below. **License:** MIT.
**Companion file:** [azure-devops.md](azure-devops.md) holds the exact Azure DevOps requests and the test server fixture.

## 1. Overview

A small desktop app that lives in the Windows notification area. It tells you at once when a pull request (PR) or a deployment approval is waiting on you, and lets you act on it from a small panel.

**v1 delivers**

1. Background monitoring from sign-in, whether or not the panel is open.
2. Windows notifications, and a count on the tray icon.
3. A panel listing what waits on you, active PRs, and running pipelines.
4. Four actions: approve a PR, complete a PR, approve a gate, reject a gate. Each is confirmed, then re-checked.
5. Several accounts and many repositories at once, in one combined list.
6. Azure DevOps Services on Windows 11, installed, signed and self-updating.

**Designed for, not built in v1:** GitHub. macOS came after v1; what differs there is in the README.

**Out of scope:** Azure DevOps Server, classic Release approvals, manual-validation tasks, setting auto-complete, commenting on threads, and any vote other than Approve.

**No server and no telemetry.** The app contacts only the platforms you configure, Microsoft sign-in, and the update host. Update checks can be turned off.

## 2. Main decisions

| Topic | Decision | Why |
|---|---|---|
| Toolkit | Tauri 2: Rust backend, web interface | Web-quality design, a small installer, and a route to macOS |
| Interface | TypeScript, React, Vite | Familiar to the most contributors. Easy to change before milestone 4 |
| Where the logic lives | All rules, network calls and secrets in Rust. The interface only displays and asks | Testable without a screen, and tokens never reach the web page |
| Platforms | One provider module each, behind a shared model | GitHub can be added without changing the panel, notifications or settings |
| Releases | One full v1, built in milestones | You chose not to ship a reduced first version |
| Notification buttons | They open the panel or the confirm dialog, and never write | Every write is confirmed |

## 3. Accounts, sources and rules

Configuration has three layers.

**Account:** one sign-in to one place. Fields: local id, provider, display name, host or organization, sign-in method, tenant (optional), read-only switch. You can add several per provider, including two accounts on the same organization.

**Source:** something to watch inside an account.
- *Azure DevOps:* a project, with all its repositories or a chosen list.
- *GitHub, later:* an organization or individual repositories.
- Pipelines belong to a project, so a repository list filters pipelines only when the run names its repository. Approvals you can act on are always shown.

**Rules:** global defaults that any source can override. A source stores only what it changes, and the settings page marks overridden values.

| Rule | Default |
|---|---|
| Which PRs wait on me | Those where I, or a group I'm in, am a reviewer. Option: all active PRs |
| Include PRs I created | Off for reviewer scope, on for all |
| Notifications | Section 9 |
| Merge strategy when nothing specifies one | Follow the repository's policy, else squash |
| Delete source branch when the PR doesn't say | No |
| Complete linked work items when the PR doesn't say | No |
| Promotion pairs (source → target; always a merge commit, source kept) | None |
| Protected branches (never deleted) | `dev`, `develop`, `test`, `main`, `master`, `release/*` |
| Ticket pattern | `^\s*(?:AB#\|#)?(\d+)\b\|\bAB#(\d+)\b` |
| Required-comment rule (6.4) | Off |

**Behaviour**
- Overlapping sources never show the same item twice.
- Every item has a key of provider, local account id, kind and the platform's own id. Names are for display only, so renaming a repository doesn't cause repeat notifications.
- Accounts are independent. One that is signed out, failing or rate-limited doesn't delay or empty the others.
- Removing an account deletes its stored secret, cached data and saved waiting items.

Example settings file. It never holds secrets:

```json
{
  "schemaVersion": 1,
  "accounts": [
    { "id": "a1", "provider": "azure-devops", "name": "Work", "organization": "contoso",
      "signIn": "azure-cli", "tenant": null, "readOnly": false }
  ],
  "sources": [
    { "id": "s1", "account": "a1", "project": "Payments", "repositories": "all",
      "rules": { "promotionPairs": [["dev", "test"], ["test", "main"]] } },
    { "id": "s2", "account": "a1", "project": "Platform", "repositories": ["api", "web"] }
  ],
  "rules": { "scope": "reviewer", "includeMine": false },
  "app": { "pollSeconds": 30, "startAtSignIn": true, "taskbarButton": false, "theme": "system" }
}
```

Unknown fields are kept when saving. A file from a newer schema version is never overwritten. An unreadable file is set aside and reported, not silently reset.

## 4. Architecture

| Part | Contains |
|---|---|
| `core` (Rust) | Shared model, rules, polling, waiting episodes, holds, settings. No interface or OS calls |
| `provider-azure-devops` (Rust) | Sign-in, reads, mapping to the shared model, checks and writes |
| `platform` (Rust) | Notifications, secret store, session lock and sleep events. One implementation per OS |
| `app` (Tauri) | Tray, windows, commands between Rust and the interface |
| `ui` (TypeScript) | Panel, confirm dialog, settings, first run |
| `fake-ado` (Rust, tests only) | Local server that imitates Azure DevOps |

A nightly job also runs every test on macOS and tries the packaged Mac app, if `main` changed that day.

### 4.1 What a provider does

| Operation | Result |
|---|---|
| Identify | Who I am, and the groups I'm in |
| Discover | Sources that can be added |
| Watch | PRs, runs and approvals. Cheap enough to run all day |
| Detail | Checks, threads, work items and stages, for the open panel and for PRs that may be ready to complete |
| Prepare an action | A fresh check, returning exactly what would happen, or a refusal |
| Execute an action | Done, queued, refused with a reason, or **unknown** |

- Each list in a read succeeds or fails separately, so one failure can't look like an empty list.
- Each provider supplies its own request plan and rate-limit handling. `core` decides only when a pass is due.
- Providers report facts; `core` applies the rules in section 6. Mergeability is the exception: the provider reports ready, blocked with reasons, or unknown, because each platform decides it differently.
- Providers declare capabilities: actions offered, merge strategies, whether you can approve your own PR, and whether a comment is allowed or required. The panel shows only what applies.

### 4.2 Checked against GitHub

This is a paper check so the shared model doesn't need reworking later. No GitHub code goes into v1.

| GitHub behaviour | What the model does |
|---|---|
| Pending deployments are listed per run, with no approval id | An approval's id is opaque text. GitHub can build one from run and environment |
| GitHub says whether the current user can approve | "Can I act" is a fact from the provider, not calculated in `core` |
| `status=waiting` finds runs repository by repository | The provider owns its request plan |
| Unchanged responses (304) don't use the main hourly limit | The provider can keep its own cache markers between passes |
| `review-requested:@me` appears to cover teams, and drops you after you review | "Review requested from me" is a fact, not derived from votes |
| Merge queues don't work through the ordinary merge call | "Queued" is a result distinct from "done" |
| A fine-grained token covers one owner only | An account can need several credentials, so secrets are keyed by account and scope |

The merge-queue and review-search rows come from summarized pages. Confirm them before building the GitHub provider.

## 5. Polling

- **Watch pass:** every 30 s per account (minimum 15 s), always. It covers the default notifications and most of the count.
- **Detail pass:** every 30 s while the panel is open, and at once when it opens. While it is closed, only for PRs that nothing but their checks could stop from completing, because those count, and for the optional notifications. At most 4 requests at a time per account.
- Never two passes at once for one account. A refresh requested during a pass runs one more afterwards.
- Honour `Retry-After` even on a successful response. Slow down when the platform reports little allowance left. On 429 or repeated failures, back off up to 5 minutes and say so.
- Every 2 minutes while the session is locked. Refresh on unlock, resume from sleep, and network return.
- Requests time out after 20 s. A failed read keeps the old cached value.

## 6. Rules

Unit-test each one.

### 6.1 PR rows

**Unresolved threads:** count open threads. Skip deleted and system threads, and the required-comment thread when that rule is on.

**Work item number:** the first linked work item. Otherwise a number matched by the configurable ticket pattern in the title, then in the source branch. Default pattern: `^\s*(?:AB#|#)?(\d+)\b|\bAB#(\d+)\b`.

**Can complete** (controls whether the button shows): not a draft, no conflicts, and every blocking check passes. No checks at all counts as passing. Checks that *couldn't be read* do not.

**Issues,** in this order:

| Condition | Text | Tone |
|---|---|---|
| `mergeStatus == "conflicts"` | `Conflict` | red |
| Signed out | `Needs sign-in` (replaces policy issues) | grey |
| Blocking policy `rejected` or `broken` | `Build failed: {name}`, or `Blocked: {name}` if it has no build | red |
| Blocking policy `running` or `queued` | `Running: {name}`, or `Waiting: {name}` if it has no build | blue |
| Unresolved threads > 0 | `{n} unresolved thread(s)` | amber |
| Required comment missing or not a pass (6.4) | configurable text | amber |
| Approval pending on a run of this PR | `Gate waiting: {environment}` | amber |

Check issues link to their build, and gate issues to their run. A run belongs to a PR when its branch is the PR's merge ref or source branch, and its repository matches when the run names one.

**Waiting on me:** my review is still needed, or the PR shows a **Complete** button.

*Complete:* any PR that can complete, whatever the scope or my vote, unless the account is read-only. It counts and is listed under "Waiting on me", but only the optional "ready to complete" notification tells about it. It keeps counting while the platform works on it.

*Review:* signed in, not a draft, in scope, and:

| My review so far | Waiting? |
|---|---|
| None | Yes |
| Approved, or approved with suggestions | No |
| Waiting for author, or rejected | Only once new commits arrive |
| I declined to review | No |

- *Reviewer scope:* I'm a reviewer directly, or through a group whose own vote is still empty. Once a teammate has approved for the group, it stops waiting on me, unless I'm also listed directly.
- *All scope:* every active PR in the source, using the same table.
- For "new commits", save the PR's source commit when my negative vote is first seen, and compare later. If the vote predates the app, start from the current commit.

This is deliberately stricter than the original panel, whose count would never have cleared after a rejection.

**State,** first match wins:

1. `stopped` (red): conflict, or a failed blocking policy
2. `next` (amber): waiting on my review, or a gate is pending on its run
3. `in-progress` (blue): a blocking policy is running or queued
4. `done` (green): can complete
5. `not-started` (grey)

**Important:** the badge and notifications use *waiting on me*, not the state. A PR with a failed build is red and may still be waiting on me.

**Sort:** next, stopped, in-progress, done, not-started; then highest PR id first.

### 6.2 Run rows

Rows are the union of active runs and runs with a pending approval. If one run has several pending approvals, show each with its own buttons. (The original kept only one per run; don't repeat that.)

**State,** first match wins: a failed stage is `stopped`; a pending approval is `next`; `inProgress` is `in-progress`; otherwise `not-started`. A run with an approval that the runs list did not return counts as in progress.

**Label:** `Waiting on approval: {environment} ({stage})`, else `Stage failed: {stage}`, else `Running`, else `Queued`. A pending approval wins the label even when a stage failed.

**Sort:** same rank, then highest build id first.

**Can I act on this approval?** The provider decides. The Azure DevOps rule is in the companion file. Approvals I've already given, or whose turn hasn't come, don't wait on me.

### 6.3 Failed reads and sign-out

These apply per account.

- A failed read never empties a list. Keep the last good list, mark it stale and show why.
- A **successful but empty** read does empty the list. No pending approvals is a healthy answer.
- Track approvals, runs and PRs separately: if only the approvals read failed, only approvals are kept from last time.
- An approval row kept from a failed read stays amber but doesn't pulse. Its buttons are off with "Can't confirm this approval is still pending".
- Signed out: keep the last lists marked stale, turn all buttons off with the sign-in message, and don't clear or raise notifications.

### 6.4 Optional rule: required comment

Off by default. Some teams require a bot comment on a PR as evidence of testing. Settings: source-branch pattern, a marker that the thread's last comment must end with, a pass pattern, and the two issue texts. On branches matching the pattern: no such thread gives the "missing" text, a thread without the pass pattern gives the "not a pass" text. That thread is never counted as unresolved.

## 7. The panel

Opens on tray click, by the taskbar, about 390 px wide, scrolling. Esc or losing focus closes it, unless a confirm dialog is open. Dark and light themes, following Windows. It can be pinned open.

**Header:** icon, title, "Updated {n} s ago" (plus "· stale"), an update button when there is one (section 12), refresh, settings. With the taskbar button on Windows, the header is also the title bar: it moves the window, a double click fills the screen, and it has minimize and close, which both minimize. Below it, notes: read errors as `Couldn't read PRs/pipelines: {reason} (showing the last read)`, and sign-in messages.

**Section "Waiting on me (n)"** comes first, then **"Pull requests (n)"** and **"Pipelines (n)"**. Empty texts: `No active PRs`, `No pipelines running or queued`, `Loading…` before the first read. With several sources, each row shows its project, plus the account when there is more than one. Filters for account, source and repository are remembered. They never change the count or notifications.

"Waiting on me" mixes PRs and runs and goes from oldest to newest by when the PR or run was created, whatever its state. Each row there says `Created {day}, {time}` in local time. One whose time couldn't be read comes last. The other two sections keep the sorts in section 6.

**PR row**
- State dot, repository, `#{id}` (link to the PR), title (click to expand)
- `{author} → {target branch} · #{work item}` (link)
- Tags: `Draft`; my vote (`You approved`, `You approved with suggestions`, `You are waiting for the author`, `You rejected`); `Auto-complete`; each issue in its tone
- Expanded: the issues as a list with links, or `No issues`
- Buttons: **Approve** when my vote is below 10, my own PRs and drafts included. **Complete** when it can complete. Buttons are filled when the PR waits on me; Complete is also filled whenever there is no Approve beside it

**Run row**
- State dot, pipeline name, `#{run number}` (link)
- The label
- `{repo}:{branch} · queued by {name} · {elapsed}`; elapsed runs from start, or from queue time if not started, as `12m` or `1h 05m`
- If the gate isn't mine: `Waits on: {approvers}.` and an `Open in {platform}` link
- If it is mine: **Approve** and **Reject**

**Look:** running `#4cc6ff`, waiting `#ffb21f`, stopped `#ff4040`, done `#5fd38d`, unknown `#8a8fa8`; adjust for contrast in the light theme. Running dots pulse gently; waiting dots pulse with an amber ring, but not when stale. They pulse three times when they appear, then stay still, so an open panel costs nothing to draw. With reduced motion on, no pulsing: use a solid amber left border. Never rely on colour alone. A disabled button always shows why.

**Accessibility:** full keyboard use, visible focus, screen-reader names. A refresh must not steal focus from a button or close an expanded row.

**Text from the platform is untrusted.** Titles, names and comments are shown as plain text, never as HTML.

**Links** are built in Rust from known ids. Only `https` links to the account's own host open, in the default browser.

## 8. Actions

**Confirm first, always.** The dialog names the exact target:

- `Approve {repo} #{id}?` with the PR title below
- `Complete {repo} #{id} into {target} now?` with the PR title below
- `Approve {pipeline} #{run} for {environment} ({stage})?` with the approval's instructions, and an optional comment
- `Reject ...?`, the same, with a **required** reason ("A reason is required to reject.")

Comments are trimmed and at most 1,000 characters. Esc cancels and focus returns to where it was.

**Then re-check against the platform with a fresh token, and only then write.** The row on screen is never trusted.

The dialog's own check also reads the item again, but reuses the app's sign-in when it has one, so that its button is ready quickly.

The Complete dialog also shows the merge strategy, whether the source branch will be deleted, and whether linked work items will be completed. If the re-check gives a different answer from the dialog, ask again.

Policy bypass is never used, whatever the PR's own options say.

Any refusal by the platform is shown on the row in its own words, cut to 300 characters.

### One click, one write

- After Confirm, the button is held: disabled, reading `Approving…`, `Completing…` or `Rejecting…`. Holding either gate button holds both. Other rows, and the PR's other button, stay usable.
- The hold ends only when a **good** read (succeeded, signed in, not stale) shows it is done: the PR is gone, my vote is 10 (for Approve), or that approval id is gone.
- Refused by the re-check or by the platform: end the hold at once and show the error.
- No answer or a timeout (40 s): the action may have gone through. Keep the hold and say so. **Never retry a write automatically.**
- After 2 minutes: release the button with "{platform} hasn't shown this yet. Check the PR there before pressing again." (or "the gate"). A later good read clears the note.
- After any action, read again at once, then after 1.5 s and 5 s.

**Enforced in Rust, not only in the interface.** Preparing an action returns a single-use confirmation id tied to that item, action and result. Executing requires it, and it expires after 2 minutes. If it expires while the dialog is open, prepare again, and ask again only if the result changed. A page reload or double click can't produce a second write.

If the app closes while a result is unknown, the hold is restored on restart, and the action is never resent.

## 9. Notifications, count and tray

| Event | Default |
|---|---|
| A PR starts waiting on my review | on |
| An approval I can act on starts waiting | on, more prominent |
| A PR I created is ready to complete | off |
| A stage failed in a run I queued | off (it needs timeline reads in the background) |
| Sign-in has stopped working | on, once per episode |

Approvals that only *others* can act on appear in the panel but never notify and never count in the badge.

**Once per episode.** An item notifies when it goes from not waiting to waiting. Save the waiting keys to disk so a restart doesn't repeat them. Remove one only when a good read shows it no longer waits. A vote reset, a PR leaving draft, or new commits after a rejection therefore notify again. A network failure never causes repeats.

**No floods.** On the very first run, show one summary ("5 PRs and 1 approval are waiting on you"). Later, if more than 3 items arrive in one pass, group them.

**Content**
- PR: `PR waiting: {repo} #{id}`, the title, and `{author} → {target}`. Buttons: *Review* (opens the panel at that row), *Open in {platform}*.
- Gate: `Approval waiting: {environment}`, and `{pipeline} #{run} ({stage})`. Buttons: *Approve…*, *Reject…* (both open the confirm dialog), *Open in {platform}*.

Withdraw a notification once its item no longer waits. Treat the arguments that come back from a click as untrusted: look the item up again. A click must also work when the app wasn't running.

Offer an optional reminder every N minutes while something waits (off by default). Windows' Do Not Disturb decides whether toasts appear; don't bypass it.

**Tray icon:** a number (`9+` above nine) when something waits on me; distinct icons for nothing waiting, signed out, and can't reach the platform. Tooltip: `2 PRs, 1 approval waiting`. Left click opens the panel. Right click: Open, Refresh now, Pause notifications (1 hour / until tomorrow), Settings, Quit.

With several accounts, a problem with one adds a small warning mark to the icon but keeps the count. The signed-out and can't-reach icons appear only when no account is working.

**Optional taskbar button:** a normal window that minimizes to the taskbar, with the count as an overlay icon and one flash when an approval arrives. An update that is counting down keeps it highlighted. Tauri provides the overlay on Windows. Reapply it when Explorer restarts.

**Single instance:** starting the app again opens the running app's panel. Don't run elevated, because Windows notifications can fail there.

### Windows notification buttons

Tauri's own plugin documents notification buttons as mobile only, so this needs our own Windows code using the `windows` crate:

- The app registers an app id (AUMID) and a COM activator for the current user at each start. The uninstaller removes them.
- The app implements `INotificationActivationCallback`, so Windows can start it when a button is pressed while it's closed.
- Button arguments carry only an item key and an action name.
- Notification calls run on their own thread. In the prototype they failed when made on the main thread while handling a message.

**Prototype result, 2026-12-24:** an activation sent through COM reached the running app, and started it after it had quit. Pressing the buttons by hand is still to be confirmed.

## 10. Sign-in and secrets

**Azure DevOps:** use the Azure CLI when it is present and signed in, otherwise a personal access token (PAT) for each organization. Each account can name a tenant, because an organization may not belong to the CLI's active one.

- Tokens stay in Rust. The interface can submit a new PAT but never read one back.
- PATs are kept in Windows Credential Manager (Keychain on macOS), never in the settings file.
- A token never appears in a log, URL, error message or notification.
- Read-only accounts work without write scopes and hide the action buttons.

**Interface lockdown:** no remote content, a strict content security policy, no direct network access, and only the Tauri permissions each window needs.

**Logs:** local and rotated. They hold times, request paths without query strings, status codes and item ids. They never hold headers, bodies, titles or comments.

## 11. First run and settings

1. Choose an organization from those the Azure CLI can see, or paste an organization or project URL.
2. The Azure CLI sign-in is detected, or a PAT is requested with the exact scopes needed.
3. Pick projects, and optionally repositories.
4. Choose reviewer or all scope, seeing how many PRs each would list now.
5. Choose start at sign-in and the taskbar button.
6. Send a test notification, and learn how to drag the icon out of the overflow menu.
7. Add another account, or finish.

Settings pages: Accounts, Sources, Rules, Notifications, General, About. Everything in section 3 is editable there; nobody has to edit the file.

## 12. Installing and updating

- A per-user installer that needs no administrator rights, published on GitHub Releases with checksums, then winget.
- An update that is found shows an **Update** button in the header with a 5-minute countdown, then installs and restarts by itself. Clicking the button installs it at once. It waits while an action is finishing, a confirm dialog is open or settings are open. If it fails, the button stays and the next check starts a new countdown. With automatic updates off, nothing is checked or installed until asked.
- Tauri updates must be signed with the project's own update key. Losing that key means existing installs can't update, so back it up outside the repository.
- Windows code signing is separate. Without it, SmartScreen warns people on install. A polished release should be signed.
- README, contributing guide, security policy, issue templates, and a statement of every host contacted.

## 13. Milestones

Each ends with something that runs.

1. **Prototype: prove the risky parts.**
   - From an *installed* build, a notification with two buttons works while the app is running **and** after it has quit.
   - The tray icon changes its number at run time, and a borderless panel opens beside it, including at 150% scaling and on a second monitor.
   - Memory is measured with the panel open, hidden and closed. That decides whether to keep the panel loaded. *Result: about 75 MB open or hidden, about 5 MB once closed fully, and about 0.3 s to reopen. So close it fully after a short idle time.*
   - Real reads work with an Azure CLI token and a PAT, and group matching is confirmed (companion file, "Check on a real organization").
   - **If closed-app buttons fail:** try MSIX packaging, then reconsider Electron.
2. **Core and the Azure DevOps provider,** against the fake server, with all rules tested.
3. **Tray, count and notifications,** with several accounts.
4. **Panel, read-only.**
5. **Actions.**
6. **Settings, first run, and sign-out states.**
7. **Release:** installer, signing, updates, documentation, accessibility pass, winget.

**Safety while building:** all write tests run against the fake server. Real Azure DevOps gets reads only. You make the first real approval or completion yourself, on something you choose.

**Setup needed first:** Rust and Microsoft's C++ build tools. All of it is now on this PC.

## 14. Acceptance checklist

Each line is at least one automated test unless marked *manual*. Ticked lines passed on 2026-12-24, against the fake server only.

**Accounts and sources**
- [x] Two accounts show in one list, and one failing leaves the other's rows, count and buttons working
- [x] Overlapping sources show an item once
- [x] A source override beats the global rule, and clearing it restores the global value
- [x] Filters don't change the count or notifications
- [ ] Removing an account removes its secret and saved state. *Each half is tested; the two together, in the app, are not*
- [x] A made-up second provider with different capabilities works with no change to `core` or the panel

**Rows**
- [x] Unresolved count includes active and pending threads only
- [x] Issues appear in order with the right text, tone and link
- [x] Can-complete: each of draft, conflict, failing blocking policy and unread policies prevents it; no policies allows it; a failing optional policy doesn't prevent it
- [x] Each PR state and its precedence; each run state; both sorts
- [x] Work item comes from the link, then the title, then the branch
- [x] My own unapproved PR gets an Approve button; a draft never counts as waiting
- [x] Reviewer scope finds me directly and through a group; all scope finds everything
- [x] A run held before it started is amber and listed before running runs
- [x] Two approvals on one run both show and act separately
- [x] A gate tied to a PR's source branch or merge ref shows on that PR
- [x] A gate for a group I'm in is mine; one for another group shows its approvers and no buttons
- [x] Each line of the "my review so far" table, including new commits after a rejection
- [x] A group's PR stops waiting once the group's vote is in

**Reads**
- [x] More than 200 active PRs are all read
- [x] Failed approvals read: old approvals stay, stale, buttons off; good empty read: gone
- [x] Failed runs read keeps only runs; failed PR read keeps only PRs
- [x] Signed out: lists stay stale, no notification is raised, signing in recovers without a restart
- [x] Account switch is followed on the next read
- [x] 401 on a read: one fresh token, one retry, then an error
- [ ] Token reused for up to an hour; writes always get a fresh one. *Tested except the one-hour limit itself*
- [x] `Retry-After` is honoured; passes never overlap; a refresh during a pass runs one more
- [x] With the panel closed, per-PR detail requests are sent only for PRs that may be ready to complete

**Actions**
- [x] Every action needs a confirm; reject without a reason sends nothing
- [x] Vote: right URL, my id, `{"vote":10}`
- [x] Complete: refused with nothing sent when inactive, draft, unmergeable, policies failing or unreadable
- [x] Complete always sends the source commit and never bypasses policy, even if the PR's options ask for it
- [x] Each completion-option rule, including another repository's policy being ignored and protected branches kept
- [x] Gate: refused with nothing sent when gone, on a different run, not mine, or approvals unreadable
- [x] The platform's refusal text reaches the row
- [x] Double click sends one write; a timeout sends no second write
- [x] A hold survives stale, failed and signed-out reads; ends on a good read that shows it done; releases after 2 minutes with the note
- [x] A focused button keeps focus across a refresh
- [x] A reused or mismatched confirmation id writes nothing; an expired one is checked again, and writes nothing if the result changed
- [x] A restart during an unknown result keeps the hold and sends nothing

**Notifications**
- [x] One per episode; none repeated after a restart or a failed read; again after a vote reset
- [x] First run gives one summary; more than 3 at once are grouped
- [x] Others' approvals don't notify or count
- [x] A notification button never writes without the confirm dialog
- [ ] *Manual:* toast, both buttons, badge, overlay, click with the app closed, Explorer restart, sleep and resume, 150% scaling, multiple monitors, light and dark, screen reader

**Secrets**
- [ ] A fake token appears in no log, settings file, error text or URL after a full run of the suite. *Log, errors and URLs are tested. The settings file has no field for a token, but typing one into the installed app is untested*
- [x] A PR title containing HTML or script is shown as text
- [x] The interface can't reach the network or read a stored secret

## 15. Needed from you

1. **Ownership.** *Confirmed on 2026-12-24.*
2. **A test organization** in Azure DevOps for reads, ideally with a team reviewer and an approval that has several approvers.
3. **Trademark check** for Yepbar before launch. The searches so far were inconclusive.
4. **Code signing.** *Decided on 2026-12-24: not for now.*
