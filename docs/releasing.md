# Releases

Pull requests are tested and packaged, but never released. A push to `main` starts a 30-minute quiet period. Another push restarts it and cancels any older build. Run the **Release now** workflow by hand on `main` to skip the wait.

Yepbar looks at everything merged since the latest published release and takes the highest bump once, from PR titles and descriptions, or the commit message for a direct push.

| Change | Version |
|---|---|
| `feat!:`, any type with `!`, or a `BREAKING CHANGE:` line | Major |
| `feat:` | Minor |
| `fix:`, `perf:` and anything not recognized | Patch |
| `docs:`, `test:`, `ci:`, `build:`, `chore:` | None |

The labels `release:major`, `release:minor`, `release:patch` and `release:none` override one PR. Two of them on one PR stop the batch.

When the build passes, **Publish Yepbar** checks that it still matches `main`, checks the installer against its signature file and checksum, commits the version, and publishes the release with generated notes. Installed copies look for `latest.json` in the latest release.

Pushing a tag such as `v1.2.3` by hand builds that version and leaves it as a draft release. Routine releases don't need this.

**The first release is by hand.** Until one is published, pushes to `main` release nothing. Running **Release now** makes 0.1.0.

## Mac

Mac work never runs on a pull request or holds up a Windows release. **Nightly Mac** runs once a night, and only if `main` changed in the past day. You can also run it by hand.

There is no Mac app yet, so for now it tests the parts a Mac version would share. When there is one, its nightly build belongs in that workflow.

The website shows "Download for Mac" as coming soon until a published release (not a draft or prerelease) has a `.dmg` file. **Site** checks after each release and once a day, then turns it into a download link.

## Set up once

1. **Update key.** *Done on 2026-12-24.* Updates must be signed, and a copy that has the old public key can never accept a new one. Make the key, then keep the private file and its password somewhere safe outside this repository.

   ```powershell
   pnpm --dir app tauri signer generate -w "$HOME\.tauri\yepbar.key"
   ```

   Put the contents of `yepbar.key.pub` in `plugins.updater.pubkey` in `app/src-tauri/tauri.conf.json`. Then store the private key and password:

   ```powershell
   Get-Content -Raw "$HOME\.tauri\yepbar.key" | gh secret set TAURI_SIGNING_PRIVATE_KEY --repo ianlee74/yepbar
   ```

   ```powershell
   gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --repo ianlee74/yepbar
   ```

2. **Deploy key**, if `main` is protected. A write deploy key in the secret `RELEASE_DEPLOY_KEY` pushes the version commit, and the ruleset must let deploy keys bypass it. Without the secret, the Actions token is used.
3. **A public repository.** Installed copies can't read releases from a private one.
4. **Windows code signing** is separate and not set up. Until it is, SmartScreen warns people who download the installer.

## winget

After the first public release, submit it once:

```powershell
wingetcreate new https://github.com/ianlee74/yepbar/releases/download/v0.1.0/Yepbar-Setup-0.1.0.exe
```

Use the id `IanLee.Yepbar`. The installer is per-user, and its type is `nullsoft`.
