# Keyring for Windows

A system-tray app that launches RuneLite logged in to any of several Jagex accounts with one click. Several clients can run at the same time. It's the Windows version of [Keyring for macOS](../README.md) and works the same way.

It never talks to Jagex. Its only job is to start `RuneLite.exe` with the right Jagex session. Its only network use is for updates: an optional daily check that asks GitHub for the latest Keyring version number, and, when you click Install, downloading that release. It sends nothing about you or your accounts.

## How it works

- **Launching.** The Jagex Launcher starts RuneLite with the session in environment variables (`JX_SESSION_ID`, `JX_CHARACTER_ID`, `JX_DISPLAY_NAME`, and sometimes `JX_ACCESS_TOKEN` / `JX_REFRESH_TOKEN`). This app does the same: it reads the session for the account you clicked from **Windows Credential Manager** and starts RuneLite with those variables. Nothing secret is written to disk or put on the command line.
- **Capturing a session ("Add account…").**
  - **Getting the flag to RuneLite.** The app starts the Jagex Launcher with `RUNELITE_ARGS=--insecure-write-credentials` in its environment. The RuneLite launcher adds that to the client arguments, so RuneLite writes the session to `%USERPROFILE%\.runelite\credentials.properties`.
  - **Handling the file.** The app reads the file within a quarter of a second, deletes it, and stores the session in Credential Manager.
  - **If the flag doesn't reach RuneLite,** the app asks before temporarily adding it to RuneLite's `settings.json`. It backs the file up first and removes the flag again afterwards.
- **Guard.** While the app is running, it checks every few seconds for a stray `credentials.properties`. Launches are refused while that file exists.

### Where things are stored

| What | Where |
|---|---|
| Sessions (secret) | Windows Credential Manager › Windows Credentials › Generic, entries named `io.github.nobluejeans.runelite-accounts/<id>` (larger sessions are split into `…#1`, `…#2`, because each entry holds at most 2,560 bytes). Stored for your user on this PC only, never roamed. |
| Backed-up old `credentials.properties` | Credential Manager, `io.github.nobluejeans.runelite-accounts/backup-<time>` |
| Nicknames, display names, order, dates (not secret) | `%APPDATA%\Keyring\accounts.json` |
| Custom RuneLite / Jagex Launcher locations, if you picked them | `%APPDATA%\Keyring\config.json` |
| Backups of RuneLite's `settings.json` (only if the fallback was used) | `%APPDATA%\Keyring\Backups\` |

**How this differs from macOS.** The Mac Keychain only lets the app that created an item read it. Windows Credential Manager has no per-app protection: any program running as your Windows user can read these entries. It's still encrypted with your Windows login (DPAPI) and isn't stored as plain text. But treat malware running as you as able to read it, the same as it could read the session the Jagex Launcher hands to RuneLite.

## Install

1. Download **`Keyring.exe`** from the [latest release](https://github.com/NoBlueJeans/Keyring/releases/latest) and put it somewhere permanent, for example `%LOCALAPPDATA%\Programs\Keyring\Keyring.exe`. It's a single file with no installer, for 64-bit Windows 10 or 11.
2. Double-click it. The app isn't code-signed, so Windows SmartScreen may say "Windows protected your PC". Click **More info**, then **Run anyway**.
3. A tray icon (two people with a key) appears. On Windows 11 it may be hidden behind the **^** arrow next to the clock. You can drag it out to keep it visible.

RuneLite is expected at `%LOCALAPPDATA%\RuneLite\RuneLite.exe` (or under Program Files), and the Jagex Launcher at `C:\Program Files (x86)\Jagex Launcher\JagexLauncher.exe`. If either is somewhere else, the app asks you to locate it once.

To check that your download matches the release, compare its checksum with the `Keyring.exe.sha256` file attached to the release. In PowerShell:

```powershell
Get-FileHash .\Keyring.exe -Algorithm SHA256
```

### Upgrading from RuneLite Accounts (the app's old name)

1. Quit **RuneLite Accounts** from its tray menu and delete `RuneLiteAccounts.exe`.
2. Start **Keyring.exe**. Your account list, settings and **Open at login** carry over automatically.
3. Keyring stores sessions under a new name in Credential Manager, so each account needs its session captured once more. Use **Re-add / refresh account ▸ (account)**; its nickname is kept.
4. Optionally, tidy up: in **Credential Manager › Windows Credentials**, remove the old generic entries that end in a long ID but don't start with `io.github.nobluejeans.runelite-accounts/`. Those are the old app's sessions, and nothing uses them anymore.

## Adding your first account

1. Click the tray icon, then **Add account…**.
2. Enter a nickname, or leave it blank to use the in-game name. Click **Continue**.
3. If an old `credentials.properties` exists, the app backs it up into Credential Manager and deletes it.
4. If the Jagex Launcher is open, the app asks to quit it. It needs to start the launcher itself.
5. The Jagex Launcher opens. Log in with the account, choose **RuneLite** for Old School, and press **Play**.
6. The window changes to **Account saved**. If it asks to add the capture setting temporarily, say Yes, close that RuneLite window, and press **Play** again.
7. Log out of the Jagex Launcher, then click **Quit Jagex Launcher**. Repeat for each account.

To test: close any RuneLite window logged in to that account, then click the account in the tray menu.

**Don't set RuneLite to "Run as administrator".** If RuneLite runs as administrator and this app or the Jagex Launcher doesn't, Windows blocks the session from reaching RuneLite. RuneLite's own code warns about this.

## Updates

Once a day Keyring asks GitHub whether a newer release exists. If one does, you get a tray notification (once per version), and **Install Keyring x.y.z…** appears at the top of the tray menu (with **What's new in x.y.z**). Click it, confirm, and Keyring downloads the new `Keyring.exe`, checks it's signed with Keyring's release key and matches that signature exactly, swaps itself for it and restarts. If anything fails, nothing changes and you're offered the release page instead.

Updates only happen when you click. **Check for updates now…** checks straight away, and **Check for updates automatically** turns the daily check off. If `Keyring.exe` is in a folder you can't write to (like Program Files), use the release page instead; keeping it in `%LOCALAPPDATA%\Programs\Keyring\` avoids that.

Versions before 1.4.0 can't install updates themselves; download 1.4.0 or later once by hand.

The check is an HTTPS request to `api.github.com`, using Windows' own TLS. It sends no account information and identifies itself only as `Keyring-update-check`.

## Launching, running clients and profiles

- Accounts with a RuneLite client open are marked **●** in the tray menu. Clicking one asks whether to bring it to the front or open another (which logs the open one out), and **Launch all** skips them. Only clients started from Keyring are recognised.
- **Rename account ▸ (account)** opens straight to that account's nickname. **Edit accounts…** renames and reorders accounts, and sets a **RuneLite profile** per account, so each opens with its own plugins and settings. Only existing profiles can be chosen. **RuneLite decides** leaves it to RuneLite, including any profile you've set as default for that account in RuneLite's Profiles panel.

## When a session expires

Use **Re-add / refresh account ▸ (account)**, then repeat the capture steps. The entry is replaced in place, and you're warned if the captured session is for a different character than before.

## Removing everything

1. In the tray menu, use **Remove account ▸ …** for each account, untick **Open at login**, then **Quit Keyring**.
2. Open **Control Panel › Credential Manager › Windows Credentials**. Under **Generic Credentials**, expand and remove every entry that starts with `io.github.nobluejeans.runelite-accounts/`, including `backup-…` ones and split parts ending in `#1`, `#2`, …. To check from a terminal, run `cmdkey /list` and look for that name.
3. Delete `%APPDATA%\Keyring` and `Keyring.exe`.
4. Make sure no plain-text session is left: delete `%USERPROFILE%\.runelite\credentials.properties` if it exists.
5. The app only adds `--insecure-write-credentials` to RuneLite's settings temporarily, and removes it itself, even after a crash (next start). To double-check, open `%LOCALAPPDATA%\RuneLite\settings.json` and make sure `clientArguments` doesn't contain it. Running RuneLite (Configure) from the Start menu shows the same setting.

## Building

On the Mac (cross-compiling):

```bash
brew install rustup mingw-w64
rustup default stable
rustup target add x86_64-pc-windows-gnu
./build-windows.sh
```

`build-windows.sh` runs the tests, builds `dist/Keyring.exe` with a `.sha256`, rewrites build-machine paths out of the binary, and refuses to finish if any remain. `./build-windows.sh release` also signs it (`.sig`) for in-app updates; that needs the maintainer's update key in the Keychain.

On Windows: install Rust from rustup.rs (with the Visual Studio C++ build tools it asks for), then run `cargo build --release` in this folder. The `.exe` is written to `target\release\Keyring.exe`.

## Code layout

- **Portable core**, unit-tested on any OS with `cargo test`:
  - `src/credentials.rs`: parser and redacted session type
  - `src/profiles.rs`, `src/running.rs`: RuneLite profiles and tracking which accounts are open
  - `src/update.rs`: version comparison, the GitHub "latest release" check, and signed-update verification and install
  - `src/secret_store.rs`: per-account storage and chunking
  - `src/settings.rs`, `src/client_log.rs`, `src/credfile.rs`, `src/env.rs`, `src/paths.rs`, `src/accounts.rs`
- **Windows-only** (`src/win/`):
  - `credman.rs`: Credential Manager
  - `system.rs`: launching, processes, the "Open at login" registry entry
  - `dialogs.rs`, `gui.rs`: tray menu and capture window, using native-windows-gui
