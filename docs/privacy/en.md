# Hamsooni Zip Privacy Policy

This policy applies to Hamsooni Zip.

Last updated: 2026-11-27. This policy is kept in the official GitHub repository as `PRIVACY.md`. Other languages are in `docs/privacy/`.

## One-line summary

Hamsooni Zip does not collect personal information.

It does not send information over the internet.

Creating and extracting archives happens only on this PC.

## Collection and transmission

Hamsooni Zip does not create accounts.

It does not collect names, email addresses, location, or advertising identifiers.

It does not send usage records to an external server.

It does not connect in order to check for updates.

As of 2026-11-27, this app has no feature that sends requests over the internet. Guidance about cloud folders looks only at the path and file attributes. It does not use the network.

## Files that stay only on this PC

Passwords are not saved in Settings.

Settings you choose stay only on this PC.

The default locations are:

If you place a `hamsooni-zip.portable` file next to the exe, settings are stored next to the exe as `hamsooni-zip.settings`.

- Settings: `%LOCALAPPDATA%\HamsooniZip\settings.txt`
- Schedule list: `schedules.txt` in the same folder
- Schedule run log: `schedule-log.txt` in the same folder
- If a scheduled-backup password is on: `sched-pw-<number>.bin` in the same folder (the password is locked with Windows Data Protection (DPAPI) so that only this Windows user on this PC can unlock it. It is deleted when the schedule is deleted or the password is turned off)
- If settings lock is on: `settings-lock.txt` in the same folder (a hash and salt only, not the password itself), and `settings-lock.fail`
- Temporary folder: `%LOCALAPPDATA%\HamsooniZip\tmp` (cleaned when a job finishes or on the next start)
- Crash records: `%LOCALAPPDATA%\HamsooniZip\crash` (not created in normal use; at most 5 files)

If you turn on scheduled compression, a user task is registered in Windows Task Scheduler. Deleting the schedule or uninstalling the app is designed to remove that task too.

If you use scheduled backups, by default a backup record text file (`_햄순이zip 백업 기록.txt`) is included inside the backup file. The record may contain the backup time, the schedule name, file names as paths relative to the backed-up folder, and the result for each; it does not include your user name or PC name. The record is stored only on your device or in the save location you chose, and the publisher does not receive or collect it. The schedule log on this PC (`schedule-log.txt`) keeps only counts and results, without file names. You can turn this feature off for each schedule.

If you use ZIP repair, a `Hamsooni Zip recovered` folder may appear in Documents only when repaired files exist. That folder may remain after the app is uninstalled.

Archives you create or extract are in the locations you chose. The app does not send them out.

The settings file holds values such as theme, language, mode (Easy, Normal, Detailed), and screen choices. If you added favorite save folders, those paths are stored too. The schedule log may keep job results and paths. These files stay only on this PC.

## Indexed ZIP and scheduled index (optional)

Only when you choose an indexed ZIP, or turn on index inclusion for a scheduled backup, an index file (`AI_INDEX.json` and similar) may be included in the archive. The index may contain relative paths inside the archive, sizes, types, and notes you wrote, and depending on settings it may include modification times and part of a checksum. The index is stored only inside the archive you created, and the publisher does not receive or collect it. If you choose to make the index public, the index and notes can be read even without the password. If you upload the archive or the index to an AI or cloud service, that content may be sent to that service; the app does not upload it for you.

## Crash records

A crash record is written only when the program stops unexpectedly, or when you choose to save diagnostic information.

The record includes values used to find the cause, such as app version, a commit identifier, Windows version, memory size, processor name, number of cores, and the kind of job.

File paths are masked. Passwords are not included.

The app does not send these records over the internet. They stay on this PC unless you copy the file yourself.

## Malware scan (optional)

Only when you turn this feature on, the contents of an archive are shown to the antivirus interface already installed on this PC (Windows AMSI).

Files are not extracted to disk first.

Hamsooni Zip does not send that content over the internet.

What the antivirus does under its own rules follows that antivirus product's guidance.

## Children

This app is not designed only for children.

It does not ask for age, create child accounts, or collect location or contacts.

## Contact

Contact: email wholog.kr@gmail.com

Publisher name: Wholog

## Changes

If this policy changes, the date on this document is updated.

There is no current design to add network features. If that kind of change is made, this policy will be updated first.
