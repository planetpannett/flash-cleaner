## Flash Cleaner 1.3.0

Download **FlashCleaner-Setup-1.3.0.exe** below and run it. It updates an earlier Flash Cleaner (including the old .msi version) and keeps your settings and scheduled clean.

### New
- **Runs as administrator**, like CCleaner: Windows asks once when Flash Cleaner opens. Then every tool that needs admin rights works straight away with no extra prompts: Manage Pools, System Restore, drivers, Drive Wiper, Repair Windows, uninstalls and app updates.
- **Updates from GitHub:** Options › About › Updates checks for new versions, and an **Update available** badge appears in the title bar. Install downloads the new Setup, updates quietly and reopens Flash Cleaner.
- **Tools › Manage Pools:** add and safely remove drives in Windows Storage Spaces pools, with repair and rebalance.
- **New logo.**

### Faster and safer
- **Faster analysis:** folders are scanned several at a time, and excluded folders are skipped.
- **Duplicate Finder** tells big files apart quickly when matching by contents.
- **Secure delete** renames files to "zzz…" before deleting them, instead of random names, so antivirus doesn't mistake it for ransomware.
- **Setup** replaces files that are still open.
- **Start menu option** explains when Setup made the shortcut.

### Tip
If your antivirus (for example Bitdefender) reports "ransomware behavior" while cleaning, set **Options › Settings › Secure Deletion** to *Simple Overwrite (zeros)*. Multi-pass methods write random data over every file, which looks like encryption to antivirus. On modern drives one pass of zeros is enough (NIST SP 800-88).
