# Security

Please report a vulnerability privately with **Report a vulnerability** on this repository's Security tab, not in an issue. Leave out real tokens.

Only the latest release gets fixes.

What Yepbar relies on:

- Tokens stay in the Rust side and in Windows Credential Manager or the Mac's Keychain. The interface can submit one but can't read one back.
- The interface loads only its own files, and its content security policy blocks all network access.
- A write needs a single-use id from a confirm dialog, which expires after two minutes, and a fresh check.
- Arguments from a notification click are untrusted. They can open a dialog and nothing more.
- Updates install only if signed with the project's key.
