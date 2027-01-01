use std::env;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use winforgex_core::disk::{disk_info, eject_disk_verbose, list_target_disks, DiskInfo, Filesystem};
use winforgex_core::error::{Error, Result};
use winforgex_core::iso::MountedSource;
use winforgex_core::plan::{build_write_plan, WritePlan};
use winforgex_core::progress::{
    format_bytes, format_duration, format_eta, CancelToken, ProgressEvent, ProgressSink,
};
use winforgex_core::unattend::UnattendOptions;
use winforgex_core::writer::{execute_write, WriteOptions};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const ANSI_GREEN: &str = "\x1b[38;2;0;255;65m";
const ANSI_DIM_GREEN: &str = "\x1b[38;2;0;179;50m";
const ANSI_MUTED: &str = "\x1b[38;2;0;107;30m";
const ANSI_RED: &str = "\x1b[38;2;255;85;85m";
const ANSI_BOLD: &str = "\x1b[1m";
const ANSI_RESET: &str = "\x1b[0m";

static SIGINT_FLAG: AtomicBool = AtomicBool::new(false);

extern "C" {
    fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
}

extern "C" fn on_sigint(_sig: i32) {
    SIGINT_FLAG.store(true, Ordering::Relaxed);
}

fn install_sigint_handler() {
    const SIGINT: i32 = 2;
    unsafe {
        signal(SIGINT, on_sigint);
    }
}

struct CliArgs {
    iso: Option<PathBuf>,
    disk: Option<String>,
    fs: Option<Filesystem>,
    patch_win11: bool,
    bypass_msa: bool,
    disable_telemetry: bool,
    skip_oobe: bool,
    unlock_editions: bool,
    eject: bool,
    eject_disk: Option<String>,
    force_eject: bool,
    allow_all_disks: bool,
    dry_run: bool,
    list_disks: bool,
    events: bool,
    yes: bool,
    no_color: bool,
    show_help: bool,
    show_version: bool,
    interactive: bool,
}

fn parse_args() -> Result<CliArgs> {
    let raw: Vec<String> = env::args().skip(1).collect();
    if raw.is_empty() {
        return Ok(CliArgs {
            iso: None,
            disk: None,
            fs: None,
            patch_win11: false,
            bypass_msa: false,
            disable_telemetry: false,
            skip_oobe: false,
            unlock_editions: false,
            eject: false,
            eject_disk: None,
            force_eject: false,
            allow_all_disks: false,
            dry_run: false,
            list_disks: false,
            events: false,
            yes: false,
            no_color: env::var_os("NO_COLOR").is_some(),
            show_help: false,
            show_version: false,
            interactive: true,
        });
    }

    let mut args = CliArgs {
        iso: None,
        disk: None,
        fs: None,
        patch_win11: false,
        bypass_msa: false,
        disable_telemetry: false,
        skip_oobe: false,
        unlock_editions: false,
        eject: false,
        eject_disk: None,
        force_eject: false,
        allow_all_disks: false,
        dry_run: false,
        list_disks: false,
        events: false,
        yes: false,
        no_color: env::var_os("NO_COLOR").is_some(),
        show_help: false,
        show_version: false,
        interactive: false,
    };

    let mut i = 0usize;
    while i < raw.len() {
        match raw[i].as_str() {
            "-h" | "--help" => args.show_help = true,
            "-V" | "--version" => args.show_version = true,
            "--iso" => {
                i += 1;
                let val = raw
                    .get(i)
                    .ok_or_else(|| Error::InvalidInput("missing path after --iso".to_string()))?;
                args.iso = Some(PathBuf::from(val));
            }
            "--disk" => {
                i += 1;
                let val = raw
                    .get(i)
                    .ok_or_else(|| Error::InvalidInput("missing disk id after --disk".to_string()))?;
                args.disk = Some(val.clone());
            }
            "--fs" => {
                i += 1;
                let val = raw
                    .get(i)
                    .ok_or_else(|| Error::InvalidInput("missing value after --fs".to_string()))?;
                args.fs = Some(Filesystem::parse(val)?);
            }
            "--patch-win11" => args.patch_win11 = true,
            "--bypass-msa" => args.bypass_msa = true,
            "--disable-telemetry" => args.disable_telemetry = true,
            "--skip-oobe" => args.skip_oobe = true,
            "--unlock-editions" => args.unlock_editions = true,
            "--eject" => args.eject = true,
            "--force-eject" => args.force_eject = true,
            "--eject-disk" => {
                i += 1;
                let val = raw.get(i).ok_or_else(|| {
                    Error::InvalidInput("missing disk id after --eject-disk".to_string())
                })?;
                args.eject_disk = Some(val.clone());
            }
            "--allow-all-disks" => args.allow_all_disks = true,
            "--dry-run" => args.dry_run = true,
            "--list-disks" => args.list_disks = true,
            "--events" => args.events = true,
            "-y" | "--yes" => args.yes = true,
            "--no-color" => args.no_color = true,
            other => {
                return Err(Error::InvalidInput(format!(
                    "unknown argument '{other}'. Run 'winforgex --help' for usage."
                )));
            }
        }
        i += 1;
    }

    Ok(args)
}

struct Theme {
    color: bool,
}

impl Theme {
    fn green(&self, s: &str) -> String {
        if self.color {
            format!("{ANSI_GREEN}{s}{ANSI_RESET}")
        } else {
            s.to_string()
        }
    }

    fn dim(&self, s: &str) -> String {
        if self.color {
            format!("{ANSI_DIM_GREEN}{s}{ANSI_RESET}")
        } else {
            s.to_string()
        }
    }

    fn muted(&self, s: &str) -> String {
        if self.color {
            format!("{ANSI_MUTED}{s}{ANSI_RESET}")
        } else {
            s.to_string()
        }
    }

    fn bold_green(&self, s: &str) -> String {
        if self.color {
            format!("{ANSI_BOLD}{ANSI_GREEN}{s}{ANSI_RESET}")
        } else {
            s.to_string()
        }
    }

    fn red(&self, s: &str) -> String {
        if self.color {
            format!("{ANSI_RED}{s}{ANSI_RESET}")
        } else {
            s.to_string()
        }
    }

    fn bar(&self, fraction: f64, width: usize) -> String {
        let clamped = fraction.clamp(0.0, 1.0);
        let filled = (clamped * width as f64).round() as usize;
        let empty = width.saturating_sub(filled);
        let fill_str = "#".repeat(filled);
        let empty_str = "-".repeat(empty);
        if self.color {
            format!(
                "{ANSI_MUTED}[{ANSI_RESET}{ANSI_GREEN}{fill_str}{ANSI_RESET}{ANSI_MUTED}{empty_str}]{ANSI_RESET}"
            )
        } else {
            format!("[{fill_str}{empty_str}]")
        }
    }
}

fn print_banner(theme: &Theme) {
    println!("{}", theme.bold_green("WinForgeX"));
    println!("{}", theme.muted(&format!("Offline Windows USB installer for macOS  v{VERSION}")));
    println!();
}

fn print_help() {
    println!("WinForgeX v{VERSION} — Offline Windows USB installer creator for macOS");
    println!();
    println!("USAGE:");
    println!("  winforgex                            Guided interactive mode");
    println!("  winforgex --iso <PATH> --disk <ID> [OPTIONS]");
    println!("  winforgex --iso <PATH> --dry-run [OPTIONS]");
    println!();
    println!("OPTIONS:");
    println!("  --iso <PATH>         Path to Windows .iso or extracted installer directory");
    println!("  --disk <ID>          Target whole disk (e.g. disk4 or /dev/disk4)");
    println!("  --fs <TYPE>          Filesystem: fat32 (default) or exfat");
    println!("  --patch-win11        Patch install.wim XML in memory to bypass Win11 checks");
    println!("  --bypass-msa         Bypass Microsoft account requirement (offline local account)");
    println!("  --disable-telemetry  Disable optional Windows telemetry & tracking prompts");
    println!("  --skip-oobe          Skip EULA, OEM registration, and Wi-Fi prompt screens");
    println!("  --unlock-editions    Write sources/ei.cfg to unlock edition selection");
    println!("  --eject              Eject target USB drive automatically after writing");
    println!("  --eject-disk <ID>    Flush and eject a target USB drive without writing");
    println!("  --force-eject        Force unmount before ejecting (use with --eject-disk)");
    println!("  --dry-run            Inspect ISO, WIM images, and split plan without erasing");
    println!("  --list-disks         Print available target disks (tab-separated)");
    println!("  --events             Emit structured tab-separated progress lines");
    println!("  --allow-all-disks    Include internal/virtual disks in selection");
    println!("  -y, --yes            Skip erase confirmation prompt");
    println!("  --no-color           Disable ANSI colors (also respects NO_COLOR env)");
    println!("  -h, --help           Show help");
    println!("  -V, --version        Show version");
}

fn prompt_line(label: &str) -> Result<String> {
    print!("{label}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

fn prompt_yes_no(label: &str, default_yes: bool) -> Result<bool> {
    let hint = if default_yes { "[Y/n]" } else { "[y/N]" };
    let input = prompt_line(&format!("{label} {hint}: "))?;
    if input.is_empty() {
        return Ok(default_yes);
    }
    match input.to_ascii_lowercase().as_str() {
        "y" | "yes" => Ok(true),
        "n" | "no" => Ok(false),
        _ => Ok(default_yes),
    }
}

fn pick_disk_interactive(theme: &Theme, include_internal: bool) -> Result<DiskInfo> {
    let disks = list_target_disks(include_internal)?;
    if disks.is_empty() {
        return Err(Error::InvalidInput(
            "no writable external USB drives found. Plug in a drive and retry.".to_string(),
        ));
    }
    println!("{}", theme.green("Target devices:"));
    for (idx, disk) in disks.iter().enumerate() {
        println!("  {} {}", theme.bold_green(&format!("[{}]", idx + 1)), disk.display_name());
    }
    let choice = prompt_line(&theme.dim("Select device number: "))?;
    let idx = choice
        .parse::<usize>()
        .ok()
        .filter(|&n| n >= 1 && n <= disks.len())
        .ok_or_else(|| Error::InvalidInput(format!("invalid device selection '{choice}'")))?;
    Ok(disks[idx - 1].clone())
}

fn print_plan_summary(theme: &Theme, plan: &WritePlan, target: Option<&DiskInfo>) {
    println!("{}", theme.bold_green("Plan"));
    println!("  {} {}", theme.dim("Source:    "), plan.source_root.display());
    println!("  {} {}", theme.dim("Filesystem:"), plan.filesystem.label());
    println!(
        "  {} {} files, {} dirs ({})",
        theme.dim("Payload:   "),
        plan.file_count,
        plan.dir_count,
        format_bytes(plan.total_bytes)
    );
    println!(
        "  {} {}",
        theme.dim("EFI boot:  "),
        if plan.has_efi_bootloader { "present" } else { "missing (Vista/7 extraction deferred to v2)" }
    );
    if let Some(img) = &plan.install_image {
        println!(
            "  {} {} ({})",
            theme.dim("Image:     "),
            img.relative_path.display(),
            format_bytes(img.source_size)
        );
        if img.requires_split {
            println!(
                "  {} split into {} .swm parts (raw copy, no temp SSD file)",
                theme.dim("Split:     "),
                img.split_part_count
            );
        } else {
            println!("  {} none (fits directly)", theme.dim("Split:     "));
        }
        if img.patch_in_memory {
            println!(
                "  {} enabled (in-memory XML -> Server)",
                theme.dim("Win11:     ")
            );
        }
        if let Some(wim) = &img.wim_info {
            println!("  {} {} edition(s)", theme.dim("Editions:  "), wim.images.len());
            for ed in &wim.images {
                let name = ed.name.as_deref().unwrap_or("(unnamed)");
                let kind = ed.installation_type.as_deref().unwrap_or("unknown");
                println!("    {} #{}: {} [{}]", theme.muted("-"), ed.index, name, kind);
            }
        }
    }
    if let Some(disk) = target {
        println!("  {} {}", theme.dim("Target:    "), disk.display_name());
    }
    println!();
}

struct TerminalProgress<'a> {
    theme: &'a Theme,
    started_at: Instant,
    last_render: Instant,
    active_lines: bool,
    last_file_name: String,
    last_copied: u64,
    last_total: u64,
    last_overall_copied: u64,
    last_overall_total: u64,
}

impl<'a> TerminalProgress<'a> {
    fn new(theme: &'a Theme) -> Self {
        let now = Instant::now();
        Self {
            theme,
            started_at: now,
            last_render: now - Duration::from_secs(1),
            active_lines: false,
            last_file_name: String::new(),
            last_copied: 0,
            last_total: 0,
            last_overall_copied: 0,
            last_overall_total: 0,
        }
    }

    fn clear_active(&mut self) {
        if self.active_lines {
            print!("\x1b[2K\r\x1b[1A\x1b[2K\r");
            let _ = io::stdout().flush();
            self.active_lines = false;
        }
    }

    fn render(&mut self, force: bool) {
        let now = Instant::now();
        if !force && now.duration_since(self.last_render) < Duration::from_millis(50) {
            return;
        }
        self.last_render = now;

        let elapsed = now.duration_since(self.started_at);
        let speed = if elapsed.as_secs_f64() > 0.25 {
            self.last_overall_copied as f64 / elapsed.as_secs_f64()
        } else {
            0.0
        };
        let remaining = self
            .last_overall_total
            .saturating_sub(self.last_overall_copied);

        let file_frac = if self.last_total > 0 {
            (self.last_copied as f64 / self.last_total as f64).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let overall_frac = if self.last_overall_total > 0 {
            (self.last_overall_copied as f64 / self.last_overall_total as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let short_name = truncate_left(&self.last_file_name, 20);
        let line1 = format!(
            "{} {:<20} {:>9} / {:<9} {:>5.1}%",
            self.theme.bar(file_frac, 20),
            short_name,
            format_bytes(self.last_copied.min(self.last_total)),
            format_bytes(self.last_total),
            file_frac * 100.0
        );
        let speed_label = if speed > 0.0 {
            format!("{}/s", format_bytes(speed as u64))
        } else {
            "--/s".to_string()
        };
        let line2 = format!(
            "{} {:<20} {:>5.1}%  {}  ETA {}  {}",
            self.theme.bar(overall_frac, 20),
            "Overall",
            overall_frac * 100.0,
            speed_label,
            format_eta(remaining, speed),
            format_duration(elapsed)
        );

        if self.active_lines {
            print!("\x1b[1A\r\x1b[2K{line1}\n\x1b[2K{line2}");
        } else {
            print!("{line1}\n{line2}");
            self.active_lines = true;
        }
        let _ = io::stdout().flush();
    }

    fn finish(&mut self) {
        self.render(true);
        if self.active_lines {
            println!();
            self.active_lines = false;
        }
    }
}

impl<'a> ProgressSink for TerminalProgress<'a> {
    fn on_event(&mut self, event: ProgressEvent) {
        match event {
            ProgressEvent::Phase { label } => {
                self.clear_active();
                println!("{} {}", self.theme.bold_green(">>"), self.theme.green(&label));
            }
            ProgressEvent::FileStart { name, size } => {
                self.last_file_name = name;
                self.last_copied = 0;
                self.last_total = size;
                self.render(false);
            }
            ProgressEvent::FileProgress {
                name,
                copied,
                file_total,
                overall_copied,
                overall_total,
            } => {
                self.last_file_name = name;
                self.last_copied = copied;
                self.last_total = file_total;
                self.last_overall_copied = overall_copied;
                self.last_overall_total = overall_total;
                let done = file_total > 0 && copied >= file_total;
                self.render(done);
            }
            ProgressEvent::FileDone {
                name,
                size,
                overall_copied,
                overall_total,
            } => {
                self.last_file_name = name;
                self.last_copied = size;
                self.last_total = size;
                self.last_overall_copied = overall_copied;
                self.last_overall_total = overall_total;
                self.render(false);
            }
            ProgressEvent::Log { message } => {
                self.clear_active();
                println!("{} {}", self.theme.muted("[info]"), message);
            }
        }
    }
}

fn truncate_left(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        return s.to_string();
    }
    if max_chars <= 3 {
        return "...".to_string();
    }
    let tail: String = chars[chars.len() - (max_chars - 3)..].iter().collect();
    format!("...{tail}")
}

struct EventProgress {
    started_at: Instant,
    last_emit: Instant,
}

impl EventProgress {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            started_at: now,
            last_emit: now - Duration::from_secs(1),
        }
    }
}

fn sanitize_field(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

impl ProgressSink for EventProgress {
    fn on_event(&mut self, event: ProgressEvent) {
        match event {
            ProgressEvent::Phase { label } => {
                println!("PHASE\t{}", sanitize_field(&label));
            }
            ProgressEvent::FileStart { name, size } => {
                println!("START\t{}\t{size}", sanitize_field(&name));
            }
            ProgressEvent::FileProgress {
                name,
                copied,
                file_total,
                overall_copied,
                overall_total,
            } => {
                let now = Instant::now();
                let done = file_total > 0 && copied >= file_total;
                if !done && now.duration_since(self.last_emit) < Duration::from_millis(50) {
                    return;
                }
                self.last_emit = now;
                let elapsed = now.duration_since(self.started_at).as_secs_f64();
                let speed = if elapsed > 0.25 {
                    (overall_copied as f64 / elapsed) as u64
                } else {
                    0
                };
                let remaining = overall_total.saturating_sub(overall_copied);
                let eta = format_eta(remaining, speed as f64);
                println!(
                    "PROG\t{}\t{copied}\t{file_total}\t{overall_copied}\t{overall_total}\t{speed}\t{eta}",
                    sanitize_field(&name)
                );
            }
            ProgressEvent::FileDone {
                name,
                size,
                overall_copied,
                overall_total,
            } => {
                println!(
                    "DONE\t{}\t{size}\t{overall_copied}\t{overall_total}",
                    sanitize_field(&name)
                );
            }
            ProgressEvent::Log { message } => {
                println!("LOG\t{}", sanitize_field(&message));
            }
        }
        let _ = io::stdout().flush();
    }
}

fn run() -> Result<()> {
    let args = parse_args()?;
    if args.show_help {
        print_help();
        return Ok(());
    }
    if args.show_version {
        println!("winforgex {VERSION}");
        return Ok(());
    }
    if args.list_disks {
        for d in list_target_disks(args.allow_all_disks)? {
            println!(
                "{}\t{}\t{}",
                d.bsd_name,
                d.size_bytes,
                sanitize_field(&d.display_name())
            );
        }
        return Ok(());
    }

    if let Some(ref raw_disk) = args.eject_disk {
        install_sigint_handler();
        let cancel = CancelToken::new();
        let watcher_flag = cancel.raw_flag();
        let watcher_stop = std::sync::Arc::new(AtomicBool::new(false));
        let watcher_stop_clone = std::sync::Arc::clone(&watcher_stop);
        let _sig_watcher = std::thread::spawn(move || {
            while !watcher_stop_clone.load(Ordering::Relaxed) {
                if SIGINT_FLAG.load(Ordering::Relaxed) {
                    watcher_flag.store(true, Ordering::Relaxed);
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });

        let info = disk_info(raw_disk)?;
        if args.events {
            println!("LOG\tTarget: {}", sanitize_field(&info.display_name()));
            let _ = io::stdout().flush();
        } else {
            println!("[info] Target: {}", info.display_name());
        }
        if info.is_internal && !args.allow_all_disks {
            watcher_stop.store(true, Ordering::Relaxed);
            return Err(Error::InvalidInput(format!(
                "refusing to eject internal disk '{}'; pass --allow-all-disks to override",
                info.bsd_name
            )));
        }
        let events_mode = args.events;
        let res = eject_disk_verbose(&info.bsd_name, args.force_eject, Some(&cancel), &mut |msg| {
            if events_mode {
                println!("LOG\t{}", sanitize_field(msg));
            } else {
                println!("[info] {msg}");
            }
            let _ = io::stdout().flush();
        });
        watcher_stop.store(true, Ordering::Relaxed);
        res?;
        if args.events {
            println!("EJECTED\t{}", sanitize_field(&info.bsd_name));
            let _ = io::stdout().flush();
        } else {
            println!("Ejected {}. Safe to unplug.", info.display_name());
        }
        return Ok(());
    }

    let theme = Theme {
        color: !args.no_color && !args.events,
    };
    if !args.events {
        print_banner(&theme);
    }

    let iso_path = match args.iso {
        Some(p) => p,
        None if args.interactive => {
            let input = prompt_line(&theme.dim("Windows ISO or folder path: "))?;
            let cleaned = input.trim_matches('\'').trim_matches('"').replace("\\ ", " ");
            if cleaned.is_empty() {
                return Err(Error::InvalidInput("ISO path cannot be empty".to_string()));
            }
            PathBuf::from(cleaned)
        }
        None => {
            return Err(Error::InvalidInput(
                "missing --iso <PATH>. Run 'winforgex --help' for usage.".to_string(),
            ));
        }
    };

    let target_disk = if args.dry_run && args.disk.is_none() {
        None
    } else if let Some(ref d) = args.disk {
        Some(disk_info(d)?)
    } else if args.interactive {
        Some(pick_disk_interactive(&theme, args.allow_all_disks)?)
    } else {
        return Err(Error::InvalidInput(
            "missing --disk <ID>. Run 'winforgex --help' for usage.".to_string(),
        ));
    };

    let filesystem = match args.fs {
        Some(fs) => fs,
        None if args.interactive => {
            let raw = prompt_line(&theme.dim("Filesystem [fat32/exfat] (default fat32): "))?;
            if raw.is_empty() {
                Filesystem::Fat32
            } else {
                Filesystem::parse(&raw)?
            }
        }
        None => Filesystem::Fat32,
    };

    let patch_win11 = if args.interactive {
        prompt_yes_no(&theme.dim("Patch Windows 11 requirements (TPM/RAM/Secure Boot)?"), false)?
    } else {
        args.patch_win11
    };

    install_sigint_handler();
    let cancel = CancelToken::new();

    // Bridge static SIGINT flag into the cancel token used by core copy/split loops.
    let watcher_flag = cancel.raw_flag();
    let watcher_stop = std::sync::Arc::new(AtomicBool::new(false));
    let watcher_stop_clone = std::sync::Arc::clone(&watcher_stop);
    let _sig_watcher = std::thread::spawn(move || {
        while !watcher_stop_clone.load(Ordering::Relaxed) {
            if SIGINT_FLAG.load(Ordering::Relaxed) {
                watcher_flag.store(true, Ordering::Relaxed);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });

    if !args.events {
        println!("{} Mounting source...", theme.bold_green(">>"));
    } else {
        println!("PHASE\tMounting source");
        let _ = io::stdout().flush();
    }
    let mounted = MountedSource::open(&iso_path)?;
    let plan = build_write_plan(mounted.path(), filesystem, patch_win11)?;
    if args.events {
        let split_info = match &plan.install_image {
            Some(img) if img.requires_split => format!("split:{} parts", img.split_part_count),
            Some(_) => "direct".to_string(),
            None => "none".to_string(),
        };
        let edition_count = plan
            .install_image
            .as_ref()
            .and_then(|i| i.wim_info.as_ref())
            .map(|w| w.images.len())
            .unwrap_or(0);
        println!(
            "PLAN\t{}\t{}\t{}\t{}\t{}\t{}",
            plan.file_count,
            plan.dir_count,
            plan.total_bytes,
            plan.filesystem.label(),
            split_info,
            edition_count
        );
        let _ = io::stdout().flush();
    } else {
        print_plan_summary(&theme, &plan, target_disk.as_ref());
    }

    if args.dry_run {
        watcher_stop.store(true, Ordering::Relaxed);
        if args.events {
            println!("DRYRUN_OK");
        } else {
            println!("{}", theme.green("Dry run complete. No disk modified."));
        }
        return Ok(());
    }

    let disk = target_disk.expect("target disk required outside dry-run");
    if !args.yes {
        println!(
            "{}",
            theme.red(&format!(
                "WARNING: ALL DATA on {} will be erased.",
                disk.display_name()
            ))
        );
        if !prompt_yes_no("Continue?", false)? {
            watcher_stop.store(true, Ordering::Relaxed);
            println!("Aborted.");
            return Ok(());
        }
    }

    let unattend = UnattendOptions {
        bypass_win11_hw: patch_win11,
        bypass_msa: args.bypass_msa,
        disable_telemetry: args.disable_telemetry,
        skip_oobe: args.skip_oobe,
        unlock_editions: args.unlock_editions,
    };

    let started = Instant::now();
    let result = if args.events {
        let mut sink = EventProgress::new();
        execute_write(
            mounted.path(),
            &disk,
            &WriteOptions {
                filesystem,
                patch_win11,
                unattend,
            },
            &cancel,
            &mut sink,
        )
    } else {
        let mut progress = TerminalProgress::new(&theme);
        let res = execute_write(
            mounted.path(),
            &disk,
            &WriteOptions {
                filesystem,
                patch_win11,
                unattend,
            },
            &cancel,
            &mut progress,
        );
        progress.finish();
        res
    };
    watcher_stop.store(true, Ordering::Relaxed);
    mounted.detach();

    let summary = result?;
    let elapsed = started.elapsed();
    if args.events {
        println!(
            "SUCCESS\t{}\t{}\t{}\t{}\t{}\t{}",
            format_duration(elapsed),
            summary.bytes_written,
            sanitize_field(&summary.volume_path),
            summary.files_written,
            summary.split_parts,
            summary.patched_images
        );
        if args.eject {
            println!("PHASE\tEjecting {}", sanitize_field(&disk.bsd_name));
            let _ = io::stdout().flush();
            match eject_disk_verbose(&disk.bsd_name, false, None, &mut |msg| {
                println!("LOG\t{}", sanitize_field(msg));
                let _ = io::stdout().flush();
            }) {
                Ok(()) => println!("EJECTED\t{}", sanitize_field(&disk.bsd_name)),
                Err(err) => println!("LOG\tEject failed: {}", sanitize_field(&err.to_string())),
            }
            let _ = io::stdout().flush();
        }
        return Ok(());
    }
    println!();
    println!(
        "{} Done in {} — {} written to {}",
        theme.bold_green("SUCCESS"),
        format_duration(elapsed),
        format_bytes(summary.bytes_written),
        summary.volume_path
    );
    println!(
        "{}",
        theme.muted(&format!(
            "Files: {}, Dirs: {}, SWM parts: {}, Patched images: {}",
            summary.files_written, summary.dirs_created, summary.split_parts, summary.patched_images
        ))
    );
    if args.eject {
        match eject_disk_verbose(&disk.bsd_name, false, None, &mut |msg| {
            println!("{} {msg}", theme.muted("[info]"));
        }) {
            Ok(()) => println!(
                "{}",
                theme.green(&format!("Ejected {}. Safe to unplug.", disk.display_name()))
            ),
            Err(err) => eprintln!(
                "{}",
                theme.red(&format!("Warning: write succeeded, but eject failed: {err}"))
            ),
        }
    }
    Ok(())
}

fn main() {
    if let Err(err) = run() {
        let plain = env::var_os("NO_COLOR").is_some()
            || env::args().any(|a| a == "--events" || a == "--no-color");
        let theme = Theme { color: !plain };
        eprintln!("{} {err}", theme.red("Error:"));
        std::process::exit(1);
    }
}
