## Flash Cleaner 1.3.1

Download **FlashCleaner-Setup-1.3.1.exe** below and run it. It updates an earlier Flash Cleaner and keeps your settings and scheduled clean.

### Fixed
- **Registry Cleaner:** if you ask for a backup and it can't be made in full, nothing is changed and you're told why. Before, the fixes went ahead anyway.
- **Secure delete:** the summary now says how many files couldn't be overwritten and were deleted normally.
- **Settings** are saved in one step, so a crash can't leave half a settings file.

### Security
- Scripts that run as administrator are now kept in a folder only administrators can open, instead of your Temp folder where another program could change them.
- A downloaded update must match the checksum GitHub lists for it.
- Updated the built-in SQLite.
