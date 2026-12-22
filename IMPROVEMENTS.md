# Flash Cleaner — improvements from BleachBit, VeraCrypt and Snappy Driver Installer Origin

The original source files are backed up in `backup_before_oss\src` next to this file.

## Cleaning (from BleachBit 6.0.6)

Rules added or extended in `src/rules.rs`, from BleachBit's cleaner definitions (`cleaners/*.xml`)
and its built-in Windows cleaner (`bleachbit/Cleaner.py`):

- **Edge, Chrome, Brave, Vivaldi:**
  - Cache now also covers the Media cache, the Dawn/WebGPU caches, and the browser-wide shader and
    extension-package caches.
  - History now also covers Archived History, Network Action Predictor, Reporting and NEL,
    History Index, MediaDeviceSalts, DIPS, DownloadMetadata and the jump-list icons.
  - Extension cookies, old-style session files and "Login Data For Account" are included.
  - Crash Reports is a new item.
- **Firefox:**
  - **Internet History** is new. It uses BleachBit's SQL, so history is removed and bookmarks stay.
  - Saved Passwords and Crash Reports are new items.
  - The jump-list and offline caches are included.
- **Windows Explorer:**
  - Every open/save dialog list (MRU), search list and network-mapping list BleachBit clears.
  - Shell bags in all six places Windows keeps them.
  - New items: Program Usage History (UserAssist) and MUI Cache. Both are off by default.
- **Windows Log Files:** adds BleachBit's log locations (Debug, security\logs, SoftwareDistribution,
  wbem\Logs, .NET Framework).
- **Temporary Files:** `%TEMP%\Low` is kept even when empty, as BleachBit does. Low-integrity
  programs such as browser sandboxes need it.
- **New applications** (listed only when the program is installed):
  - Thunderbird cache
  - Office diagnostic logs and recent-files list
  - Windows Media Player cache and recent files
  - Paint and WordPad recent files
  - WinRAR history
  - Adobe Acrobat cache
  - FileZilla recent servers
  - More VS Code caches
  - The roaming Java cache
- **Secure delete:**
  - Hard-linked files are no longer overwritten. Overwriting one would destroy the data under its
    other names too.
  - After overwriting, the file is cut to zero length and renamed before deletion, so its name and
    size don't linger in the file table (BleachBit's `wipe_name`). Since 1.3.0 the new name is
    z's of the same length, as CCleaner does, not random letters: overwriting files and giving
    them random names is what ransomware does, and antivirus flagged it.
  - Read-only files are made writable first.
- **Cookie databases:** when cookies are trimmed with a keep list, removed rows are overwritten
  (SQLite `secure_delete`), then the database is compacted (`VACUUM`), as BleachBit's "vacuum" does.

## Wipe methods (checked against VeraCrypt 1.26.31)

`src/wipe_std.rs` (moved out of `settings.rs`):

- **Random passes use Windows' secure random generator (BCryptGenRandom).** The old xorshift
  generator was seeded from the clock, so its "random" data could be predicted. VeraCrypt only
  ever uses cryptographic random data for wiping.
- **7-pass DoD 5220.22-M (ECE) now matches VeraCrypt's `Wipe7Dod5220`:** a random byte R0, its
  complement !R0, random data, random bytes R1 and R2, !R2, then random data. The three bytes are
  picked fresh for every wipe. The old version wrote fixed 0x00/0xFF and random passes in a
  different order.
- The 1-pass, 3-pass DoD and 35-pass Gutmann methods were checked pass by pass against VeraCrypt
  and already matched. `cargo test` runs a port of VeraCrypt's `WipeBuffer` against these four
  methods.
- The Drive Wiper's progress text names the actual pattern of each pass.

## Drivers (approach from Snappy Driver Installer Origin r889)

New: `src/driver_match.rs` (matching logic, tested) and `src/drivers_local.rs` (Windows side).
These add a second section to the Driver Updater page:

- **Devices that need attention:** every device with a problem code, including devices with no
  driver at all. Windows Update's list doesn't show these.
- **From the device makers:** the official driver pages or tools for your graphics card (NVIDIA,
  AMD, Intel) and your motherboard or PC maker, detected from the hardware IDs and the board name.
- **Install from a driver folder:** choose a folder, for example a driver downloaded from the
  maker's site and unzipped.
  - Every `.inf` in it is read for this PC's architecture and Windows build.
  - Each driver is matched to your devices and ranked the way SDIO and Windows rank drivers: a
    hardware-ID match beats a compatible-ID match, signed beats unsigned, then newer date and
    version.
  - Only drivers that are a better match, or newer with the same match, are ticked.
  - Each package's catalog signature is checked; unsigned or invalid packages can't be installed.
  - Installing goes through Windows' `pnputil`, after a restore point.
- **Restore point before driver installs:** for both the folder installs and Windows Update
  installs, as SDIO 2.0.5 added.

SDIO's own driver packs are downloaded by torrent from third parties, so Flash Cleaner does not
download them. Its driver sources are Windows Update, the device makers, and folders you choose.

## Version 1.1.0 additions

### Cleaning

- **Files in use are removed at the next restart.** Windows does this with
  `MoveFileEx(DELAY_UNTIL_REBOOT)`, as in BleachBit. It needs Flash Cleaner to run as administrator.
  Turn it on or off in Options › Advanced.
- **Open browsers:** before a clean that includes a running browser, Flash Cleaner offers to close
  it the normal way, so tabs come back. You can then close and clean, clean anyway, or cancel.
  Turn the prompt off in Options › Advanced.
- **Clean history:** every Custom Clean, Health Check and scheduled clean is logged to
  `%APPDATA%\FlashCleaner\history.log`, and shown in Options › History.
- **Scheduled cleaning:** in Options › Schedule, choose daily or weekly at a set time.
  - Windows Task Scheduler runs `flash-cleaner.exe --auto-clean` in the background.
  - It cleans the items ticked in Custom Clean.
  - Browsers that are open are skipped until the next run.
- **Tools › Windows Clean-up:**
  - DISM component store analysis and clean-up, with optional `/ResetBase`.
  - Removal of Windows.old and upgrade leftovers through Disk Clean-up's own handlers.

### Drive Wiper

- **Entire Drive now writes every sector of the volume directly**, the way VeraCrypt does. The
  drive is then formatted empty. An elevated copy of Flash Cleaner (`--raw-wipe`) does the writing
  and reports progress back.
- **SSDs are detected.** Flash Cleaner explains NIST SP 800-88's advice for SSDs (one pass, then
  TRIM), offers to switch to one pass, and tells the SSD to erase the freed blocks afterwards with
  `Optimize-Volume -ReTrim`.

### Drivers

- **Drivers are backed up before updates.** Before Windows Update or driver-folder installs, the
  drivers the devices use now are exported with `pnputil /export-driver` to
  `Documents\Flash Cleaner Backups\Drivers\<date>`. The Driver Updater has a "Driver backups" link.

### Registry Cleaner

- **Every result shows its full text.** The problem, the data and the full registry path wrap
  instead of being cut off, and you can select and copy them.
- **Results are grouped by category,** with a count, a one-line explanation and a tick box for the
  whole group. Each category also has a hover explanation in the scan list.
- **Search box** for the results.
- **"Details"** shows what the fix does, with these buttons:
  - **Open in Registry Editor** opens that key.
  - **Never report this entry** adds the single entry, not the whole key, to Options › Exclude.
  - **Copy** copies the entry's text.
- **Safer:**
  - Missing-service entries are marked "check before removing" and are not ticked by default.
  - Entries Windows won't let anyone change are marked "Protected by Windows" and can't be ticked.
  - System-wide entries show "Needs administrator" when you aren't running as administrator,
    with a "Restart as administrator" button.
- **Fewer false alarms:** 32-bit programs' "Program Files" paths are checked under both Program
  Files folders.
- **More found:** 32-bit COM components (WOW6432Node\CLSID) and 32-bit App Paths are now scanned.
- **Clearer results after fixing:** a deleted key is checked to be really gone. Entries that
  couldn't be fixed stay on the list with the reason (needs administrator, protected by Windows,
  in use).

### Installer

- `installer\build-release.bat` builds the release program and an .msi installer with the WiX
  Toolset, which it installs if needed. The installer:
  - installs to Program Files and adds a Start menu entry
  - appears in Settings › Apps for uninstalling
  - upgrades older versions
  - removes the scheduled clean when Flash Cleaner is uninstalled

## Licences

BleachBit and SDIO are GPL-3.0. VeraCrypt's wipe code is Apache-2.0 (TrueCrypt-derived parts are
under the TrueCrypt License).

- No source files were copied. Lists of folders, registry keys and SQL statements were taken from
  BleachBit, and the ranking rules were re-implemented in Rust.
- The VeraCrypt port in `wipe_std.rs` is used only in tests.
- If you ever distribute Flash Cleaner, keep this file with it, and check the GPL terms for the
  parts based on BleachBit and SDIO.

## 1.2.0

- **Tools › Manage Pools** (new page, separate from Storage Space): Windows Storage Spaces pools
  with their storage spaces (mirror/parity, drives needed, thin size) and drives.
  - **Add drives…**: only empty, poolable drives (never the Windows drive); warns that they're
    erased and that USB drives can drop out; shows the new pool size; optional rebalance.
  - **Remove…**: safety checks first — pool healthy, enough working drives stay for every space's
    layout (two-way mirror 2, three-way 5, parity 3, dual parity 7, or its columns), enough free
    space on the others. Any failed check blocks the removal (no override) and says how to fix it.
    Removal retires the drive, rebuilds/moves its data, checks nothing is left, then removes it;
    "Stop and keep" or any error puts the drive back in use.
  - **Repair pool** and **Rebalance pool**; cluster (Storage Spaces Direct) pools are view only.
  - Works the same on Windows 11 and Windows Server 2025 (Desktop Experience).
- **New logo**: green bucket with a yellow lightning bolt.
- **Setup .exe** (FlashCleaner-Setup-<version>.exe): Welcome, Location, Options, Install, Finish;
  replaces an older .msi install (keeping the scheduled clean), adds Settings › Apps entry and an
  uninstaller (with an option to delete settings). `build-release.bat msi` still makes the .msi.

## 1.3.1

- **Registry Cleaner:** if you ask for a backup and it can't be made in full, nothing is changed and you're told why. Before, the fixes went ahead anyway.
- **Secure delete:** the summary now says how many files couldn't be overwritten and were deleted normally.
- **Settings** are saved in one step, so a crash can't leave half a settings file.
- Scripts that run as administrator are now kept in a folder only administrators can open, instead of your Temp folder where another program could change them.
- A downloaded update must match the checksum GitHub lists for it.
- Updated the built-in SQLite.

## 1.3.0

- **Runs as administrator**, like CCleaner: Windows asks once when Flash Cleaner opens. Every tool
  that needs admin rights (Storage Spaces, restore points, drivers, wipes, repairs, uninstalls,
  app updates) then runs straight away, with no extra prompts and without the hidden
  "Start-Process -Verb RunAs" PowerShell launches antivirus programs watch for. Links and folders
  still open as you, through Explorer. An existing scheduled clean is re-created with highest
  privileges so it keeps running.
- **Updates from GitHub** (Options › About › Updates): checks the latest release of
  planetpannett/flash-cleaner when it starts (can be switched off), shows an "Update available"
  badge in the title bar, downloads the new Setup and installs it quietly (`--silent --launch`),
  then opens Flash Cleaner again. The Software Updater's background check now has a switch there too.
- **Faster analysis:** folder-based items are scanned several at a time; excluded folders are
  skipped instead of being read and filtered out afterwards.
- **Duplicate Finder:** "same contents" compares the first 64 KB first and only reads files in full
  when their starts match, so big files are told apart quickly.
- **Secure delete** renames files to z's before deleting them, not random names (see above).
- **Options › Settings › Start menu:** when Setup added the Start menu shortcut for everyone, this
  now says so instead of a switch that couldn't remove it.
- **Setup:** `--silent --launch` for the updater.
- Built and tested on GitHub (Windows) on every push; releases carry the Setup .exe.

