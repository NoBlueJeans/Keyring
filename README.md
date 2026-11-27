<p align="center">
  <img src="docs/icon.png" width="128" height="128" alt="Keyring icon">
</p>

<h1 align="center">Keyring</h1>

<p align="center">
  <b>Launch RuneLite as any of your Jagex accounts with one click, from the macOS menu bar or the Windows system tray.</b><br>
  An Old School RuneScape multi-account launcher. No Jagex Launcher round-trips, and several clients can run at once.
</p>

<p align="center"><i>Named after the OSRS key ring, one item that holds all your keys. Keyring keeps all your account sessions in one place: your Mac's Keychain, or Windows Credential Manager.</i></p>

<p align="center">
  <img alt="macOS 14+" src="https://img.shields.io/badge/macOS-14%2B-black?logo=apple">
  <img alt="Windows 10/11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4">
  <img alt="Apple Silicon and Intel" src="https://img.shields.io/badge/arch-Apple%20Silicon%20%7C%20Intel-555">
  <img alt="Swift 6" src="https://img.shields.io/badge/Swift-6-F05138?logo=swift&logoColor=white">
  <img alt="Never contacts Jagex" src="https://img.shields.io/badge/network-update%20check%20only-2ea44f">
</p>

> [!TIP]
> **On Windows?** Keyring for Windows is a system-tray app with the same features. Download `Keyring.exe` from the [latest release](https://github.com/NoBlueJeans/Keyring/releases/latest), and see [windows/README.md](windows/README.md) for setup. The rest of this page covers the Mac version.

> [!NOTE]
> This is an unofficial personal project. It isn't affiliated with or endorsed by Jagex or RuneLite. It only starts the RuneLite client you already have installed, the same way the Jagex Launcher does. Use it at your own risk.

---

## Why

With several separate Jagex accounts (different emails), the official route is to log out of the Jagex Launcher, log in as the next account, and press Play, every time. Keyring captures each account's session once, keeps it in your macOS Keychain, and puts every account in a menu-bar menu (the Windows tray menu is the same):

```text
 ┌────────────────────────────────────┐
 │ Install Keyring 1.6.0…             │  ← only when an update is available
 │ What's new in 1.6.0                │
 ├────────────────────────────────────┤
 │ ● Main (Zezima)                    │  ← ● = open; click to bring it to the front
 │ Ironman (Iron Zezima)              │  ← click to launch RuneLite as this account
 │ Alt                                │
 ├────────────────────────────────────┤
 │ Launch all                         │  ← skips accounts that are already open
 ├────────────────────────────────────┤
 │ Add account…                       │
 │ Edit accounts…                     │  ← rename, reorder, RuneLite profile per account
 │ Re-add / refresh account…          │
 │ Remove account…                    │
 ├────────────────────────────────────┤
 │ ✓ Open at login                    │
 │ ✓ Check for updates automatically  │
 │ Check for updates now…             │
 ├────────────────────────────────────┤
 │ About Keyring (1.5.1)              │  ← shows the installed version
 │ Quit Keyring                       │
 └────────────────────────────────────┘
```

## Features

- **One-click launch** of any saved account, and **Launch all** with a short gap between clients.
- **Multiple clients at once**, because each launch is independent and nothing is shared on disk.
- **Knows what's open**: accounts with a client open are marked ●. Clicking one offers to bring it to the front rather than logging it out with a second login, and **Launch all** skips accounts that are already open.
- **A RuneLite profile per account**: open each account with its own RuneLite profile (plugins, layout, settings).
- **Edit accounts**: rename and reorder accounts.
- **A guided "Add account" flow** that opens the Jagex Launcher, waits for you to press Play, and saves the session automatically.
- **Sessions stored only in the macOS Keychain**, never in plain-text files.
- **Menu-bar only**: no Dock icon, and an optional **Open at login**.
- **Never talks to Jagex.** The only network request is an optional daily update check that asks GitHub for the latest version number.
- **One-click updates**: when a new release is out, **Install Keyring x.y.z…** downloads it, checks its signature, installs it and restarts.
- **Builds with Apple's Command Line Tools.** Full Xcode isn't needed.

## How it works

The Jagex Launcher starts RuneLite with the account's session in environment variables (`JX_SESSION_ID`, `JX_CHARACTER_ID`, `JX_DISPLAY_NAME`, and sometimes `JX_ACCESS_TOKEN` / `JX_REFRESH_TOKEN`). Keyring does exactly the same, using a session it saved earlier:

```text
 Add account (once per account)
 ───────────────────────────────
 Keyring ──opens──▶ Jagex Launcher (with RUNELITE_ARGS=--insecure-write-credentials)
                                   │ you log in and press Play
                                   ▼
                              RuneLite writes ~/.runelite/credentials.properties
                                   │ picked up within ¼ s
                                   ▼
 Keyring: chmod 600 → read → delete the file → save to Keychain

 Launch (every time)
 ───────────────────
 Keychain ──▶ Keyring ──env vars──▶ /Applications/RuneLite.app
```

`--insecure-write-credentials` is RuneLite's own client option for saving a Jagex session. The app adds it through the `RUNELITE_ARGS` environment variable of the Jagex Launcher it opens, so RuneLite's settings aren't touched. If that ever doesn't reach RuneLite, the app asks before adding the option to RuneLite's launcher settings temporarily. It backs the file up first and removes the option again afterwards.

## Requirements

- macOS 14 (Sonoma) or later
- [RuneLite](https://runelite.net) installed at `/Applications/RuneLite.app`
- The Jagex Launcher, only needed when adding or refreshing an account
- To build from source: Apple's Command Line Tools (`xcode-select --install`)

## Download

1. Download **`Keyring-<version>-macOS.zip`** from the [latest release](https://github.com/NoBlueJeans/Keyring/releases/latest). It's a universal app for both Apple Silicon and Intel Macs.
2. Unzip it and drag **Keyring.app** into **Applications**.
3. Open it. The first time, macOS blocks it, because the app isn't signed with a paid Apple Developer ID or notarised by Apple.
   1. Click **Done** (or **OK**) on the warning.
   2. Open **System Settings › Privacy & Security** and scroll down to the message about "Keyring".
   3. Click **Open Anyway**, then confirm with your password.

   You only need to do this once. If you'd rather use Terminal, this removes the download flag instead:

   ```bash
   xattr -dr com.apple.quarantine /Applications/"Keyring.app"
   ```

To check that your download matches the release, compare its checksum with the `.sha256` file attached to the release:

```bash
shasum -a 256 ~/Downloads/Keyring-*-macOS.zip
```

## Build from source

```bash
git clone https://github.com/NoBlueJeans/Keyring.git
cd Keyring
./build.sh
open ~/Applications/"Keyring.app"
```

`build.sh` runs the unit tests, builds a release binary, assembles the `.app` bundle (Info.plist and icon), ad-hoc code-signs it and installs it to `~/Applications`.

| Command | What it does |
|---|---|
| `./build.sh` | Test, build, sign and install |
| `./build.sh test` | Run the unit tests only |
| `./build.sh bundle` | Build `build/Keyring.app` without installing |
| `./build.sh release` | Build a universal app with local paths stripped, zip it, and sign it for in-app updates (maintainer only: needs the signing certificate and update key in the Keychain) |

## Usage

### Add your first account

1. Click the menu-bar icon (two people with a key), then **Add account…**.
2. Enter a nickname, or leave it blank to use the in-game display name.
3. If the Jagex Launcher is open, the app asks you to quit it. It needs to start the launcher itself.
4. In the Jagex Launcher that opens, log in, choose **RuneLite** as the Old School client, and press **Play**.
5. The window changes to **Account saved** as soon as RuneLite starts.
6. **Log out of the Jagex Launcher and quit it** before adding the next account.

### Launch

Click an account in the menu, or choose **Launch all**. Accounts with a RuneLite client open are marked **●**: clicking one offers **Bring to Front** (or **Open Another**, which logs the open one out), and **Launch all** skips them. Only clients started from Keyring are recognised; Keyring tags each launch with a harmless `KEYRING_ACCOUNT` id to tell them apart.

### Edit accounts and RuneLite profiles

**Edit accounts…** lets you rename accounts, change their menu order, and choose a **RuneLite profile** for each, so each account opens with its own plugins and settings. Only existing RuneLite profiles are offered, because RuneLite would silently create an empty profile for an unknown name. Profiles with spaces in their names can't be passed to RuneLite at launch, so rename those in RuneLite first.

**RuneLite decides** (the default) leaves the choice to RuneLite, which also lets you mark a profile as the default for an account in its Profiles panel ("Set profile as default for the current RuneScape account"). That works with Keyring too.

### When a session expires

If RuneLite opens but can't log in, choose **Re-add / refresh account…**, pick the account, and repeat the capture steps. The saved session is replaced in place, and you're warned if it belongs to a different character.

### Updates

Once a day Keyring asks GitHub whether a newer release exists. If one does, **Install Keyring x.y.z…** appears at the top of the menu (with **What's new in x.y.z** next to it). Click it, confirm, and Keyring:

1. downloads the release's signature file and checks it was signed with Keyring's release key,
2. downloads the new app and checks it matches that signature exactly,
3. checks the new app is Keyring, at that version, code-signed by the same certificate,
4. swaps itself for the new version and restarts.

If any check fails, nothing changes and you're offered the release page instead. Updates only ever happen when you click. **Check for updates now…** checks straight away, and **Check for updates automatically** turns the daily check off.

Versions before 1.4.0 can't install updates themselves; download 1.4.0 or later once by hand, and from then on updates are one click.

### Remove an account

**Remove account…** deletes the account's session from the Keychain.

## Security

| What | Where | Notes |
|---|---|---|
| Jagex sessions | Login Keychain, service `io.github.nobluejeans.runelite-accounts` | One item per account, *when unlocked, this device only*, never synced to iCloud |
| Nicknames, display names, order | `~/Library/Application Support/Keyring/accounts.json` | Contains no secrets |
| A pre-existing `credentials.properties` | Keychain item `backup-<date>` | Backed up rather than overwritten |

- Session values are never logged, printed or written to a file by the app. The credentials type redacts itself when printed, and a unit test checks that.
- Only the five `JX_*` keys are read from the file or passed to RuneLite. Any inherited `JX_*`, `RUNELITE_ARGS` or `RUNELITE_VMARGS` variables are removed before launch.
- A background check catches any stray `credentials.properties` and offers to move it into the Keychain. Launches are refused while one exists.
- **The one unavoidable plain-text moment:** RuneLite's capture option writes the session to disk in plain text. The app shrinks that to well under a second during "Add account" and never writes the session anywhere itself.
- **Signed updates:** every release file is signed with an Ed25519 key that lives only in the maintainer's Keychain, never on GitHub. The app has the public key built in and refuses any update whose signature, platform, version or contents don't match, so a compromised GitHub account alone can't push a malicious update.
- **Network:** the only connections the app ever makes are for updates: an HTTPS request to `api.github.com` for this repository's latest release number, and (only when you click Install) downloading that release's files from GitHub. It sends no account information, uses no cookies or stored credentials, and identifies itself only as `Keyring-update-check`. The link it opens is built from the version number, never taken from GitHub's response. Turn it off with **Check for updates automatically**.
- **Environment exposure:** while RuneLite runs, other processes running as your user can read its environment. That's the same exposure as launching from the Jagex Launcher.

## Troubleshooting

<details>
<summary><b>macOS asks for my password to use a Keychain item</b></summary>

The app is ad-hoc signed, so after every rebuild macOS sees it as a new app. Enter your login password and choose **Always Allow**.
</details>

<details>
<summary><b>I can't see the menu-bar icon</b></summary>

On MacBooks with a notch, a full menu bar can hide icons behind the notch. Quit some other menu-bar apps, or use a menu-bar manager to reveal it.
</details>

<details>
<summary><b>"credentials.properties exists" when launching</b></summary>

A plain-text session file is sitting in `~/.runelite`, and RuneLite might use it instead of the account you picked. Keep the app running and it offers to move the file into the Keychain within a few seconds. You can also delete the file yourself: `rm ~/.runelite/credentials.properties`.
</details>

<details>
<summary><b>The add-account window keeps waiting</b></summary>

Make sure you pressed **Play** in the Jagex Launcher with **RuneLite** selected as the client. Opening RuneLite directly doesn't produce a session. If RuneLite started without the capture option, the app asks to add it temporarily: say yes, close that RuneLite window, and press Play again.
</details>

## Uninstall

1. In the menu, **Remove account…** each account, untick **Open at login**, then quit the app.
2. Delete the app and its data:

   ```bash
   rm -rf ~/Applications/"Keyring.app" ~/Library/"Application Support/Keyring"
   ```

3. Remove any Keychain items that are left, including `backup-…` ones. Repeat this until it reports that the item could not be found:

   ```bash
   security delete-generic-password -s io.github.nobluejeans.runelite-accounts
   ```

4. Make sure no plain-text session is left:

   ```bash
   rm -f ~/.runelite/credentials.properties
   ```

5. Optionally, check that RuneLite's client arguments don't include `--insecure-write-credentials`. The app removes it itself, even after a crash.

   ```bash
   /Applications/RuneLite.app/Contents/MacOS/RuneLite --configure
   ```

## Development

```text
Package.swift
build.sh                      build, sign and install script
scripts/release-signer.swift  signs release files with the update key (maintainer only)
scripts/make-icon.swift       draws the app icon
Sources/
  KeyringCore/                no UI, fully unit-tested
    JagexCredentials.swift      credentials.properties parser and redacted session type
    KeychainStore.swift         generic-password Keychain wrapper
    GameLauncher.swift          starts RuneLite with the session in its environment
    RuneLiteSettings.swift      temporary settings.json edit (fallback only)
    UpdateChecker.swift         daily "update available" check against GitHub releases
    UpdateInstaller.swift       signed-update verification, install and relaunch
    RuneLiteProfiles.swift      reads RuneLite's profile list for the per-account picker
    RunningClients.swift        finds open clients Keyring started (by their KEYRING_ACCOUNT tag)
    CredentialsFile.swift, ClientLog.swift, AccountStore.swift, Paths.swift
  Keyring/                    SwiftUI MenuBarExtra app
    KeyringApp.swift            the menu
    AppModel.swift              accounts, launching, the stray-file guard
    CaptureSession.swift        the guided add / refresh window
    EditAccountsWindow.swift    rename, reorder and choose a profile per account
Tests/KeyringCoreTests/
```

The tests use [Swift Testing](https://developer.apple.com/documentation/testing) and cover the parser (including display names with spaces and escapes), redaction, the Keychain wrapper (with throwaway items), settings backup and restore, and the launch environment. Run them with `./build.sh test`.

## Licence

No licence yet. All rights reserved while the repository is private.
