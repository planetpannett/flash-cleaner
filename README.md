# Flash Cleaner 1.3.0

<p align="center"><img src="assets/icon_256.png" alt="Flash Cleaner logo" width="128"></p>

A PC cleaner for Windows 11 and Windows Server, in the style of CCleaner, written in Rust.

## Screenshots

Each picture follows your GitHub theme (light or dark).

**Custom Clean:** choose what's cleaned in each browser, Windows and your apps.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/custom-clean-dark.png">
  <img src="docs/screenshots/custom-clean-light.png" alt="Flash Cleaner Custom Clean page" width="760">
</picture>

**Tools › Manage Pools:** add drives to a Storage Spaces pool, or take one out safely. This picture shows an example pool.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/manage-pools-dark.png">
  <img src="docs/screenshots/manage-pools-light.png" alt="Flash Cleaner Manage Pools page" width="760">
</picture>

**Options › About:** version, updates from GitHub, and this PC.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/about-dark.png">
  <img src="docs/screenshots/about-light.png" alt="Flash Cleaner About page with the Updates box" width="760">
</picture>

## Install

Download `FlashCleaner-Setup-<version>.exe` from [Releases](https://github.com/planetpannett/flash-cleaner/releases) and run it.

- A step-by-step wizard: Welcome, Location, Options, Install, Finish.
- **Upgrades:** if Flash Cleaner is already installed, whether the old .msi version or an earlier copy of this installer, Setup says so on the first page. It then closes the running app, removes the old version and installs the new one. Settings and the scheduled clean are kept.
- **Uninstalling:** Settings › Apps › Flash Cleaner › Uninstall. Settings in `%APPDATA%\FlashCleaner` are kept unless you tick "Also delete my settings".
- Flash Cleaner runs as administrator, like CCleaner, so Windows asks once each time it opens.

## Updates

Options › About › Updates checks this repository's latest release. If it's newer, Flash Cleaner downloads the Setup, installs it quietly and opens again. It also checks quietly when it starts (can be switched off), and shows **Update available** in the title bar when there's a newer version.

## What it does

- **Health Check:** one-click scan and clean of the most common junk, with a summary.
- **Custom Clean:**
  - Browsers: Edge, Chrome, Brave, Vivaldi and Firefox.
  - Windows: temp files, logs, Recycle Bin, Explorer lists and shell bags.
  - Many apps, each listed only when it's installed.
  - Rules are based on BleachBit's.
  - Options: keep chosen sites' cookies, remove files in use at the next restart, offer to close open browsers first.
- **Optimizer:** startup programs and the apps using the most memory.
- **Driver Updater:**
  - Driver updates from Windows Update.
  - Devices that need attention.
  - Links to the device makers' official driver pages.
  - Installs from a driver folder you choose, matched to your devices the way Snappy Driver Installer Origin does.
  - Signed drivers only, with a restore point and driver backup first.
- **Software Updater:** app updates through winget.
- **Tools:**
  - **Uninstall** programs.
  - **Registry Cleaner**, with a backup first.
  - **Startup**.
  - **Disk Analyzer**.
  - **Duplicate Finder**.
  - **Drive Wiper**:
    - Free space or a whole drive.
    - SSD-aware, with TRIM.
    - Wipe methods checked against VeraCrypt's.
  - **Repair Windows** (DISM and SFC).
  - **Storage Space**.
  - **Manage Pools**: Storage Spaces pools.
    - Add drives.
    - Take a drive out safely: Flash Cleaner checks the copies first and moves the data off before removing it.
    - Repair and rebalance.
  - **System Restore**.
  - **Windows Clean-up** (DISM component store, Windows.old).
- **Options:**
  - Secure deletion.
  - Include and Exclude lists.
  - Cookies to keep.
  - Users to clean.
  - Daily or weekly scheduled cleaning.
  - Clean history.
  - Light or dark mode.

## Build

Needs Rust (stable) and the Visual Studio C++ Build Tools.

Double-click `installer\build-release.bat`. It builds the app and makes `installer\FlashCleaner-Setup-<version>.exe`.

To release a new version:

1. Change `version` in `Cargo.toml`.
2. Push.
3. Publish a release tagged `v<version>`.

GitHub builds the Setup on Windows and attaches it to the release.

## Credits

- Cleaning rules adapted from [BleachBit](https://www.bleachbit.org/) (GPL v3).
- Wipe methods checked against [VeraCrypt](https://veracrypt.io/).
- Driver matching follows [Snappy Driver Installer Origin](https://www.snappy-driver-installer.org/) (GPL v3).

Built with [Claude](https://claude.ai) by Anthropic.

## Licence

GPL v3. See [LICENSE](LICENSE).
