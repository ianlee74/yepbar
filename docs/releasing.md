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

Mac work never runs on a pull request or holds up a Windows release.

- **Nightly Mac** runs once a night, and only if `main` changed in the past day. It runs every test on a Mac, tries the app against the imitation of Azure DevOps, and builds an unsigned package. You can also run it by hand, on any branch. Its screenshots and package are in the run's artifacts. Tick **sign** to get a signed and notarized copy to try on a real Mac before a release.
- **Release Mac** runs once a day. If the latest release has no Mac app, it builds one from that release's tag, signs and notarizes it, and adds the `.dmg`, the update file and `latest-mac.json`. Run it by hand to skip the wait. Without the Apple secrets below it does nothing, because macOS blocks an app that isn't notarized.

Installed Macs look for `latest-mac.json` in the latest release, so they see an update once **Release Mac** has added it.

The website shows "Download for Mac" as coming soon until a published release (not a draft or prerelease) has a `.dmg` file. **Site** checks after each release, after **Release Mac**, and once a day, then turns it into a download link.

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
5. **Apple signing**, for the Mac app. The names match JobTracker's, and so can the values: a Developer ID certificate and a notarization key belong to the Apple account, not to one app. [JobTracker's guide](https://github.com/ianlee74/JobTracker/blob/main/docs/mac-signing.md) says how to make them. GitHub never shows a saved secret again, so use the originals.

   | Secret | Value |
   |---|---|
   | `MAC_CERTIFICATE_P12_BASE64` | The Developer ID Application certificate with its key, as `.p12`, in base64 |
   | `MAC_CERTIFICATE_PASSWORD` | The password of the `.p12` |
   | `APPLE_API_KEY_P8_BASE64` | The App Store Connect key, `AuthKey_<KEYID>.p8`, in base64 |
   | `APPLE_API_KEY_ID` | Its key ID |
   | `APPLE_API_ISSUER` | The issuer ID |

## winget

After the first public release, submit it once:

```powershell
wingetcreate new https://github.com/ianlee74/yepbar/releases/download/v0.1.0/Yepbar-Setup-0.1.0.exe
```

Use the id `IanLee.Yepbar`. The installer is per-user, and its type is `nullsoft`.
