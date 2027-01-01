<p align="center">
  <img src="assets/icon-512.png" alt="WinForgeX Icon" width="128" height="128" />
</p>

<h1 align="center">WinForgeX</h1>

<p align="center">
  Offline Windows USB installer creator for macOS. Pure Rust core (<code>std</code> only, zero external crates) with a native AppKit GUI.
</p>

<p align="center">
  <img src="assets/screenshot.png" alt="WinForgeX macOS app screenshot" width="380" />
</p>

## Features

- **Native macOS app + CLI:** lightweight AppKit UI (`WinForgeX.app`) driving the pure Rust engine (`winforgex-engine`).
- **Pure-Rust MS-WIM v1.13 engine:** parses `install.wim`, patches edition XML in memory (`--patch-win11`), and splits `>4 GiB` images into FAT32 `.swm` parts in a single pass with no temp SSD copy.
- **Offline `autounattend.xml` and `ei.cfg` options:**
  - Bypass Windows 11 TPM, Secure Boot, RAM, CPU, storage, and disk checks (`LabConfig` + `MoSetup`).
  - Bypass Microsoft account requirement (`BypassNRO` / local offline account).
  - Disable optional telemetry and privacy prompts.
  - Skip Wi-Fi, EULA, OEM registration, and OOBE screens.
  - Unlock all editions via `sources/ei.cfg`.
- **Coalesced I/O:** reused 4 MiB copy buffer, `BufWriter`-backed `.swm` splitting, macOS `fcntl(F_RDAHEAD)`, short-write and `EINTR` handling, and no multi-GB USB read-back.
- **Live progress & logs:** current file and byte-weighted overall progress bars, percentage, MB/s, ETA, elapsed timer, and timestamped verbose logs for large files, WIM patches/splits, and eject steps (`NO_COLOR`-aware in CLI).
- **Sleep prevention (GUI):** optional `Prevent Mac from sleeping while writing` checkbox (enabled by default), using native `NSActivityIdleSystemSleepDisabled` only during active writes so the display can still lock while preventing idle sleep mid-flash.
- **Safe target selection & eject:** lists external writable whole disks only by default, verifies disk identity before erase, writes `.metadata_never_index` so Spotlight does not slow writes or lock the USB, and supports timed verbose eject with a Force Eject fallback if Finder or Spotlight holds the volume.
- **100% offline & private:** zero external Rust crates, zero network code, zero telemetry, zero idle background timers.

## Install

Download `WinForgeX-v0.1.2-macos-arm64.zip` from the Releases page, unzip, and move `WinForgeX.app` to `/Applications`.

Because release builds are ad-hoc signed, macOS Gatekeeper may ask you to allow the app on first launch (`xattr -dr com.apple.quarantine /Applications/WinForgeX.app` or **System Settings → Privacy & Security → Open Anyway**).

## Build from Source

```sh
cargo test
cargo build --release
```

CLI binary outputs to `target/release/winforgex`.

To build the native macOS app bundle:

```sh
mkdir -p WinForgeX.app/Contents/MacOS WinForgeX.app/Contents/Resources
cp macos-app/Info.plist WinForgeX.app/Contents/Info.plist
cp assets/AppIcon.icns WinForgeX.app/Contents/Resources/AppIcon.icns
cp target/release/winforgex WinForgeX.app/Contents/MacOS/winforgex-engine
clang -fobjc-arc -framework Cocoa -O2 macos-app/main.m -o WinForgeX.app/Contents/MacOS/WinForgeX
codesign --force --deep --sign - WinForgeX.app
```

> **Note:** Keep the bundled Rust binary named `winforgex-engine`. On case-insensitive APFS, naming it `winforgex` collides with the `WinForgeX` GUI executable.

## CLI Usage

Interactive guided mode:

```sh
winforgex
```

Dry run (inspect ISO, editions, and split plan without erasing):

```sh
winforgex --iso ~/Downloads/Win11.iso --fs fat32 --patch-win11 --dry-run
```

Non-interactive write with all offline options and auto-eject:

```sh
winforgex --iso ~/Downloads/Win11.iso --disk disk4 --fs fat32 \
  --patch-win11 --bypass-msa --disable-telemetry --skip-oobe \
  --eject --yes
```

Standalone eject:

```sh
winforgex --eject-disk disk4
winforgex --eject-disk disk4 --force-eject
```

### Flags

| Flag | Description |
| --- | --- |
| `--iso <PATH>` | Path to Windows `.iso` or extracted installer directory |
| `--disk <ID>` | Target whole disk (e.g. `disk4` or `/dev/disk4`) |
| `--fs <TYPE>` | Filesystem: `fat32` (default) or `exfat` |
| `--patch-win11` | Patch `install.wim` XML and add `LabConfig` bypass keys |
| `--bypass-msa` | Allow offline local account during setup |
| `--disable-telemetry` | Disable optional telemetry and tracking prompts |
| `--skip-oobe` | Skip Wi-Fi, EULA, OEM registration, and OOBE screens |
| `--unlock-editions` | Write `sources/ei.cfg` to unlock edition selection |
| `--eject` | Flush and eject target USB drive after writing |
| `--eject-disk <ID>` | Flush and eject a target USB drive without writing |
| `--force-eject` | Force unmount before ejecting (with `--eject-disk`) |
| `--dry-run` | Inspect source and split plan without modifying any disk |
| `--list-disks` | Print available target disks (tab-separated) |
| `--events` | Emit structured tab-separated progress lines |
| `--allow-all-disks` | Include internal/virtual disks in selection |
| `-y`, `--yes` | Skip erase confirmation prompt |
| `--no-color` | Disable ANSI colors (also respects `NO_COLOR`) |

## Current Scope (v0.1.2)

- macOS only (`hdiutil` + `diskutil`).
- Non-solid `install.wim` splitting and XML patching in pure Rust. Solid WIM / `install.esd` > 4 GiB on FAT32 exits with a clear message suggesting `--fs exfat`.
- Windows Vista / 7 `bootmgfw.efi` extraction and optional local Legacy BIOS support are deferred to v0.2.

## License

MIT — see [LICENSE](LICENSE).
