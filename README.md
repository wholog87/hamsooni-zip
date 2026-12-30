# Hamsooni Zip 🐹

[Website](https://wholog87.github.io/hamsooni-zip/) · [Microsoft Store](https://apps.microsoft.com/detail/9N8W5XM9VLV2)

Hamsooni Zip is a Windows app that creates ZIP and 7Z archives and extracts ZIP, 7Z, RAR, TAR, and other archive formats.

One portable `.exe`, no ads, no background processes, no network access. (Korean: [README.ko.md](README.ko.md))

## Download

| Version | Download |
|---|---|
| v1.0.1 (latest) | [hamsooni-zip.exe](https://github.com/wholog87/hamsooni-zip/releases/download/v1.0.1/hamsooni-zip.exe) · [Release page](https://github.com/wholog87/hamsooni-zip/releases/tag/v1.0.1) · [All releases](https://github.com/wholog87/hamsooni-zip/releases) |


Version **1.0.1** · Windows 10/11 x64 · Rust + egui · MIT (own code). See [License](#license)

## Key features

- **Indexed ZIP (`--ai-zip`):** a ZIP with an index file (`AI_INDEX.json`) at the front. File names, types and notes can be searched without extracting. Choose "Indexed ZIP" under Method in the compression settings, or use `--ai-zip` on the command line. For existing ZIP, 7Z and RAR files, "Add table of contents…" writes a new ZIP with an index next to the original (the original is kept). "Find inside archives" reads this index directly.

  **Known issue (2026-12-30):** A bug has been found in which some Indexed ZIP files cannot be opened by other programs, such as 7-Zip. A fix is in progress. In version 1.0.1, this occurred with Indexed ZIP files containing 300, 500, and 1,000 files; whether it occurs depends on the number of files and their names. Hamsooni Zip can extract these files. The fix is planned for version 1.1. Until then, use a regular ZIP for files you send to others.

  Regular archives created without an index are not affected by this bug and open normally.

- **Compression receipt (`--receipt`):** optionally writes `name.receipt.txt` (Korean UI: `.압축영수증.txt`) next to the archive, with the creation time, size, SHA-256 and other details (off by default). Drop the receipt onto the window to compare it with the archive next to it. On the command line, `--receipt` creates it and `receipt` checks it.
- **Preview:** press Space to view images, text and document contents inside an archive without extracting.
- **Command line:** list, extract, create, test and more also work from the command line (see [Command line](#command-line)).

## What it does

- **Extract / open:** ZIP, 7Z, RAR (RAR4/RAR5, passwords, multi-part), TAR, GZ, TGZ, BZ2, XZ, ZST, LZ, LZMA, LZ4, Z, ISO, UDF, IMG, CAB, WIM, LZH, ARJ, CPIO, RPM, DEB, XAR, DMG, VHD, MSI, CHM and more (statically linked 7-Zip 26.06 engine plus native Rust readers). Split archives: open any part (`.001`, `.z01`, `.part1.rar`, `.r00`, …).
- **Create:** ZIP (Deflate by default; Zstd or Store when selected), 7Z (LZMA2, optional AES-256 with encrypted file names), TAR / TAR.GZ / TAR.XZ / TAR.ZST, split volumes. Self-extracting `.exe` is for the command line and Detailed mode. Gmail and many other mail services block exe files and archives containing them.
- **Passwords:** AES-256 for ZIP and 7Z. Optional legacy ZipCrypto for ZIPs that must open in Windows Explorer (marked as weak, off by default). Passwords are not saved or logged.
- **Auto-folder extract:** one top-level item is extracted as is; several go into a new folder. Existing files are kept (new files become `name (2)`). "Merge and extract" asks per conflict and sends replaced files to the Recycle Bin.
- **Temporary files:** removed when a job finishes or is cancelled. Leftovers from a crash are cleaned up on the next start. The settings folder, file associations and context menu are removed by "Remove completely".
- **Safety:** blocks zip-slip (`../`, absolute/drive paths, ADS, reserved names), skips links, checks free space and real written size (zip-bomb defence), keeps the "downloaded from the internet" mark, NFC-normalises Mac names, resolves case collisions, and extracts to a private temp folder first. If you edit a previewed file, the app asks before discarding it. If the app closes suddenly, the edited file is moved to the Documents folder under “Hamsooni Zip recovered”.
- **Korean & legacy names:** CP949 (and Japanese/Chinese/Western code pages) for old ZIPs; optional CP949 names when creating ZIPs for old tools.
- **12 UI languages:** Korean, English, Japanese, Chinese (Simplified/Traditional), German, Spanish, French, Indonesian, Portuguese, Russian, Vietnamese. Screen-reader names via AccessKit.
- **Tidy search options:** In Detailed mode you can change how Archive tidy-up searches (folder depth, maximum number of archives, network-read speed, and the per-file time limit). Easy and Normal modes use the defaults.
- **Small windows:** On a short window or with larger text, the tidy table, footer buttons, and settings list stay on screen.
- **Install is optional:** portable by default. A full or custom install stays under `%LOCALAPPDATA%` (no admin). File associations are off by default and do not take over formats Windows already handles. "Remove completely" removes only what Hamsooni Zip created. Updating keeps your file associations.
- **Tools:** test archives (several at once), verify after compressing + SHA-256, ZIP repair, compare two archives, preview (Space), estimated result size before compressing, optional compression receipt, remove hidden info (helper files, photo GPS), "Ready to send" split sizes, "Archive tidy-up" (find old or duplicate archives in Downloads and move only the chosen ones to the Recycle Bin), scheduled compression.
- **Malware scan (optional, Windows AMSI):** shows each file inside an archive to the antivirus already installed on the PC (e.g. Microsoft Defender) from memory. Nothing is extracted to disk, and Hamsooni Zip itself uses no network.

## Ads and network access

- There are no ads.
- The program does not connect to the internet, not even to check for updates.
- There is one exception. About 6 months after the portable exe was built, a "new house" notice appears. If the user then clicks "Let's go", the default browser opens the GitHub Releases page. The program itself does not connect.

## Download

Download from the official [GitHub Releases](https://github.com/wholog87/hamsooni-zip/releases) page.

| Channel | What you get | Signature |
|---|---|---|
| **GitHub Releases** | Source code + `hamsooni-zip.exe` (portable, can also install itself), `SHA256SUMS.txt`, and for the LGPL: `relink-kit.zip` + `7zip-26.06-hamsooni-src.zip` | **Not code-signed** (see ["Windows protected your PC"](#windows-protected-your-pc)) |

The portable `hamsooni-zip.exe` from GitHub is not code-signed. Check the hash against `SHA256SUMS.txt` before running it. Some antivirus tools may flag an unsigned executable.

### Checking the SHA-256 (GitHub download)

Compare the value with the one in `SHA256SUMS.txt` on the release page:

```bat
certutil -hashfile hamsooni-zip.exe SHA256
```

or in PowerShell: `Get-FileHash .\hamsooni-zip.exe -Algorithm SHA256`.
If the values differ, do not run the file.

### "Windows protected your PC"

Because the GitHub exe is not code-signed, SmartScreen may show **Windows protected your PC** the first time. Check the SHA-256 first, then click **More info** → **Run anyway**.

## Updates and security

- The **portable version from GitHub** does not update itself. Visit the release page now and then. About 6 months after the exe was built, a "new house" notice appears (Let's go / Later / Don't ask for 6 months). "Let's go" only opens the releases page in your default browser; the program itself does not connect.
- Limit: an urgent security fix released within those 6 months cannot be announced through the notice. Such fixes are announced on GitHub.
- The official download source is GitHub. Do not download or run files from other sites.

## Limits and inconveniences of the portable program

- The interface is drawn by the program itself, so depending on the window size, display scaling or language, some text may be clipped or shifted.
- **The exe is not code-signed** (see above). Some antivirus tools may flag new unsigned executables.
- Windows x64 (an ARM64 build exists but is untested on real hardware). RAR files can be extracted but not created (UnRAR license).
- The Windows 11 "new" context menu entry needs a signed package, so the portable exe uses the classic menu ("Show more options"). No built-in update check (by design: no network).
- Malware scan: AMSI returns no threat names (only which antivirus scanned), may find nothing if real-time protection is off, and does not open archives nested inside archives. It is not a replacement for your antivirus.
- ZIP repair recovers what can be read; it cannot recreate damaged data.
- Non-Korean translations were made with machine translation; corrections welcome.
- PKWARE strong encryption with 3DES/RC2/certificates is not supported (password + AES is).

## Contact

For questions and bug reports, use GitHub Issues or email `wholog.kr@gmail.com`.

To report a bug, create a diagnostic file with Help → ℹ About → "Save diagnostics", check the preview for sensitive file names or paths, and attach the saved file.

The privacy policy is kept in `PRIVACY.md` in this repository. Other languages are in `docs/privacy/`.

## Building

The release exe is cross-compiled on Linux:

```sh
rustup target add x86_64-pc-windows-gnu
# llvm-mingw (UCRT) 20261020 unpacked to ~/tools (or set LLVM_MINGW=/path)
./build-windows.sh          # -> dist/portable/x64/hamsooni-zip.exe (+ relink kit, notices)
sha256sum dist/portable/x64/hamsooni-zip.exe
cargo test                  # core tests run on Linux
```

The build script uses llvm-mingw 20261020 by default.

Useful environment variables for testing: `HZ_CONFIG_DIR` (separate settings folder), `HZ_NO_ASSOC=1` (do not touch associations), `HZ_7Z_SERIAL=1` (disable parallel 7Z extraction).

## Command line


```
hamsooni-zip l <archive>                  list
hamsooni-zip x <archive> <dest>           extract
hamsooni-zip a <result> <inputs…>         create
  [--password P] [--format zip|7z|tar|…] [--method deflate|zstd|store] [--zipcrypto]
  [--threads N] [--verify] [--receipt[=summary|list|hashes]] [--split email|fat32|10M] …
  [--ai-zip]                               indexed ZIP
hamsooni-zip t <archive…>                 test
hamsooni-zip repair <zip>                 repair a ZIP into a new file
hamsooni-zip scan <archive> [items…]      malware scan via AMSI (exit 10 = found, 11 = AMSI unavailable)
hamsooni-zip receipt <file.receipt.txt>   check an archive against its compression receipt
```

`--password` on the command line can be seen by other programs on the same PC
(e.g. Task Manager). Use it only for testing/automation.

## License

- Hamsooni Zip's own code: **MIT**. See [LICENSE](LICENSE)
  (Copyright (c) 2026 Wholog).
- **Name and marks:** The names "Hamsooni Zip" and "햄순이zip", and the logo, icons, hamster character, and photos of the hamster (such as `assets/easter/hamsooni.webp`), are not licensed under the MIT License. Forks and modified versions must use a different name and logo, must not use the photos, and must not imply that they are official. Downloads are available only from the official GitHub repository.
- Bundled third-party code keeps its own license. Full texts are in
  [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt):
  - **7-Zip 26.06** (statically linked): GNU LGPL 2.1+ (some BSD / public domain).
    A relink kit and the 7-Zip source are shipped so you can relink a modified
    7-Zip. Its RAR decoder files are additionally under the unRAR restriction.
  - **UnRAR 7.23** (via `unrar_sys`, official stable source dated 2026-06-27):
    UnRAR license. The official restriction (paragraph 2) is included here in
    full:

    UnRAR source code may be used in any software to handle
    RAR archives without limitations free of charge, but cannot be
    used to develop RAR (WinRAR) compatible archiver and to
    re-create RAR compression algorithm, which is proprietary.
    Distribution of modified UnRAR source code in separate form
    or as a part of other software is permitted, provided that
    full text of this paragraph, starting from "UnRAR source code"
    words, is included in license, or in documentation if license
    is not available, and in source code comments of resulting package.

    The 7-Zip copy of the unRAR restriction is also included. See
    [LICENSE](LICENSE) and [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt)
    for the full texts.
  - **Rust crates**: their own licenses (mostly MIT / Apache-2.0), listed with
    full texts.
- **HWP preview attribution:** This product was developed with reference to
  Hancom's publicly available HWP document file (.hwp) specification.
  본 제품은 한컴의 HWP 문서 파일(.hwp) 공개 문서를 참고하여 개발하였습니다.
  Hancom programs, viewers, and fonts are not bundled or redistributed.
  Preview shows text only, from the public specification.
- [TERMS.txt](TERMS.txt) is the short end-user notice shown in the app.
- **Icons**: the archive-format icons (`assets/icons/fmt-*`) are drawn from scratch by our own
  script [`tools/icons/gen_seed_icons.py`](tools/icons/gen_seed_icons.py) and are MIT like the rest
  of the app (badge lettering is rendered with the Nunito font, SIL OFL 1.1; the font itself is not shipped).
