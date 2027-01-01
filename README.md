<p align="center">
  <img src="assets/icon-512.png" alt="WinForgeX Icon" width="128" height="128" />
</p>

<h1 align="center">WinForgeX</h1>

<p align="center">
  Offline Windows USB installer creator for macOS, written in pure Rust (<code>std</code> only, zero external crates).
</p>

## Features

- Guided interactive mode (`winforgex`) or scriptable CLI flags.
- Pure-Rust MS-WIM v1.13 parser, in-memory XML patcher (`--patch-win11`), and single-pass raw-stream `.swm` splitter for FAT32 (`>4 GiB`).
- No temp SSD copy and no multi-GB SHA-1 read-back from USB.
- Reused 4 MiB copy buffer with macOS `fcntl(F_RDAHEAD)` and short-write/`EINTR` handling.
- Live Matrix-green ANSI progress bars (current file + byte-weighted overall), percentage, speed, ETA, and elapsed timer (`NO_COLOR`-aware).
- Safe disk filtering (external writable whole disks only by default) with pre-erase identity verification.
- `--dry-run` inspection mode and automatic read-only ISO unmount on exit or `Ctrl+C`.
- 100% offline to build and run; zero telemetry and zero network code.

## Build

```sh
cargo build --release
cargo test
```

Binary outputs to `target/release/winforgex`.

## Usage

Interactive mode:

```sh
./target/release/winforgex
```

Dry run (no erase):

```sh
./target/release/winforgex --iso ~/Downloads/Win11.iso --fs fat32 --patch-win11 --dry-run
```

Non-interactive write:

```sh
./target/release/winforgex --iso ~/Downloads/Win11.iso --disk disk4 --fs fat32 --patch-win11 --yes
```

## Current Scope (v0.1.0)

- macOS only (`hdiutil` + `diskutil`).
- Non-solid `install.wim` splitting and XML patching in pure Rust. Solid WIM / `install.esd` > 4 GiB on FAT32 exits with a clear message suggesting `--fs exfat`.
- Windows Vista / 7 `bootmgfw.efi` extraction and optional local `--grub4dos-dir` Legacy BIOS support are deferred to v0.2.

## License

MIT — see [LICENSE](LICENSE).
