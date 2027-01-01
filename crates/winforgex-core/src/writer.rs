use std::fs;
use std::path::Path;
use std::time::Instant;

use crate::copy::{
    copy_file_with_buffer, free_space_bytes, random_msdos_volume_name, DEFAULT_COPY_BUFFER_SIZE,
    SMALL_FILE_STATVFS_THRESHOLD,
};
use crate::disk::{erase_disk_mbr, DiskInfo, Filesystem};
use crate::error::{Error, Result};
use crate::plan::build_write_plan;
use crate::progress::{format_bytes, format_duration, CancelToken, ProgressEvent, ProgressSink};
use crate::unattend::{write_answer_files, UnattendOptions};
use crate::wim::{
    split_wim_raw, write_patched_wim_raw, DEFAULT_SWM_MAX_PART_SIZE, FAT32_MAX_FILE_SIZE,
};

const VERBOSE_LOG_FILE_THRESHOLD: u64 = 10 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct WriteOptions {
    pub filesystem: Filesystem,
    pub patch_win11: bool,
    pub unattend: UnattendOptions,
}

#[derive(Clone, Debug)]
pub struct WriteSummary {
    pub volume_path: String,
    pub bytes_written: u64,
    pub files_written: usize,
    pub dirs_created: usize,
    pub split_parts: usize,
    pub patched_images: usize,
}

pub fn execute_write(
    source_root: &Path,
    target_disk: &DiskInfo,
    options: &WriteOptions,
    cancel: &CancelToken,
    sink: &mut dyn ProgressSink,
) -> Result<WriteSummary> {
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }

    sink.on_event(ProgressEvent::Phase {
        label: "Scanning Windows image".to_string(),
    });
    let plan = build_write_plan(source_root, options.filesystem, options.patch_win11)?;

    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }

    let volume_name = random_msdos_volume_name("WFX_", 7)?;
    sink.on_event(ProgressEvent::Phase {
        label: format!(
            "Erasing {} as {} ({volume_name})",
            target_disk.bsd_name,
            options.filesystem.label()
        ),
    });
    let volume_path = erase_disk_mbr(target_disk, options.filesystem, &volume_name)?;
    let dest_root = Path::new(&volume_path);

    // Prevent macOS Spotlight (mds) from indexing the installer USB during writes and blocking eject.
    if fs::File::create(dest_root.join(".metadata_never_index")).is_ok() {
        sink.on_event(ProgressEvent::Log {
            message: "Created .metadata_never_index to suppress Spotlight indexing".to_string(),
        });
    }

    let avail = free_space_bytes(dest_root)?;
    sink.on_event(ProgressEvent::Log {
        message: format!(
            "Target free space: {} (required: {})",
            format_bytes(avail),
            format_bytes(plan.total_bytes)
        ),
    });
    if plan.total_bytes > avail {
        return Err(Error::NotEnoughSpace {
            required: plan.total_bytes,
            available: avail,
        });
    }

    sink.on_event(ProgressEvent::Phase {
        label: "Writing files".to_string(),
    });

    let mut buffer = vec![0u8; DEFAULT_COPY_BUFFER_SIZE];
    let mut overall_copied = 0u64;
    let overall_total = plan.total_bytes;
    let mut files_written = 0usize;
    let mut dirs_created = 0usize;
    let mut split_parts = 0usize;
    let mut patched_images = 0usize;

    for entry in &plan.entries {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let src_path = source_root.join(&entry.relative_path);
        let dst_path = dest_root.join(&entry.relative_path);

        if entry.is_dir {
            fs::create_dir_all(&dst_path)?;
            dirs_created += 1;
            continue;
        }

        let display_name = entry
            .relative_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();

        if entry.size >= SMALL_FILE_STATVFS_THRESHOLD {
            let parent = dst_path.parent().unwrap_or(dest_root);
            let free = free_space_bytes(parent)?;
            if entry.size > free {
                return Err(Error::NotEnoughSpace {
                    required: entry.size,
                    available: free,
                });
            }
        }

        if entry.is_install_image {
            let requires_split =
                options.filesystem == Filesystem::Fat32 && entry.size > FAT32_MAX_FILE_SIZE;

            sink.on_event(ProgressEvent::FileStart {
                name: display_name.clone(),
                size: entry.size,
            });

            if requires_split {
                let dst_dir = dst_path.parent().unwrap_or(dest_root);
                let base_overall = overall_copied;
                let file_started = Instant::now();
                sink.on_event(ProgressEvent::Log {
                    message: format!(
                        "Preparing {} ({}) for FAT32 split{}",
                        display_name,
                        format_bytes(entry.size),
                        if options.patch_win11 {
                            " + Win11 patch"
                        } else {
                            ""
                        }
                    ),
                });
                let (parts, patched) = split_wim_raw(
                    &src_path,
                    dst_dir,
                    DEFAULT_SWM_MAX_PART_SIZE,
                    options.patch_win11,
                    &mut buffer,
                    cancel,
                    |copied, total| {
                        let contribution = if total > 0 {
                            ((copied as f64 / total as f64).min(1.0) * entry.size as f64) as u64
                        } else {
                            0
                        };
                        sink.on_event(ProgressEvent::FileProgress {
                            name: display_name.clone(),
                            copied,
                            file_total: total,
                            overall_copied: base_overall.saturating_add(contribution),
                            overall_total,
                        });
                    },
                )?;
                let elapsed = file_started.elapsed();
                let secs = elapsed.as_secs_f64();
                let speed = if secs > 0.1 {
                    format!("{}/s", format_bytes((entry.size as f64 / secs) as u64))
                } else {
                    "--/s".to_string()
                };
                split_parts = parts.len();
                patched_images += patched;
                overall_copied = overall_copied.saturating_add(entry.size);
                files_written += parts.len();
                sink.on_event(ProgressEvent::Log {
                    message: format!(
                        "Split {} into {split_parts} .swm part(s) in {} ({speed}){}",
                        display_name,
                        format_duration(elapsed),
                        if patched > 0 {
                            format!(" (patched {patched} image(s) in memory)")
                        } else {
                            String::new()
                        }
                    ),
                });
                sink.on_event(ProgressEvent::FileDone {
                    name: display_name,
                    size: entry.size,
                    overall_copied,
                    overall_total,
                });
                continue;
            }

            if options.patch_win11 {
                let ext = entry
                    .relative_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if ext == "wim" {
                    let base_overall = overall_copied;
                    let file_started = Instant::now();
                    sink.on_event(ProgressEvent::Log {
                        message: format!(
                            "Copying {} ({}) with in-memory Win11 patch...",
                            display_name,
                            format_bytes(entry.size)
                        ),
                    });
                    let (_written, patched) = write_patched_wim_raw(
                        &src_path,
                        &dst_path,
                        &mut buffer,
                        cancel,
                        |copied, total| {
                            let contribution = if total > 0 {
                                ((copied as f64 / total as f64).min(1.0) * entry.size as f64) as u64
                            } else {
                                0
                            };
                            sink.on_event(ProgressEvent::FileProgress {
                                name: display_name.clone(),
                                copied,
                                file_total: total,
                                overall_copied: base_overall.saturating_add(contribution),
                                overall_total,
                            });
                        },
                    )?;
                    let elapsed = file_started.elapsed();
                    let secs = elapsed.as_secs_f64();
                    let speed = if secs > 0.1 {
                        format!("{}/s", format_bytes((entry.size as f64 / secs) as u64))
                    } else {
                        "--/s".to_string()
                    };
                    patched_images += patched;
                    overall_copied = overall_copied.saturating_add(entry.size);
                    files_written += 1;
                    sink.on_event(ProgressEvent::Log {
                        message: format!(
                            "Copied {} in {} ({speed}, patched {patched} image(s) in memory)",
                            display_name,
                            format_duration(elapsed)
                        ),
                    });
                    sink.on_event(ProgressEvent::FileDone {
                        name: display_name,
                        size: entry.size,
                        overall_copied,
                        overall_total,
                    });
                    continue;
                }
            }
        }

        if options.filesystem == Filesystem::Fat32 && entry.size > FAT32_MAX_FILE_SIZE {
            return Err(Error::InvalidInput(format!(
                "{} exceeds FAT32's 4 GiB limit; use --fs exfat",
                entry.relative_path.display()
            )));
        }

        let is_large = entry.size >= VERBOSE_LOG_FILE_THRESHOLD;
        let file_started = is_large.then(Instant::now);
        if is_large {
            sink.on_event(ProgressEvent::Log {
                message: format!("Copying {} ({})...", display_name, format_bytes(entry.size)),
            });
        }
        sink.on_event(ProgressEvent::FileStart {
            name: display_name.clone(),
            size: entry.size,
        });
        let base_overall = overall_copied;
        copy_file_with_buffer(&src_path, &dst_path, &mut buffer, cancel, |copied| {
            sink.on_event(ProgressEvent::FileProgress {
                name: display_name.clone(),
                copied,
                file_total: entry.size,
                overall_copied: base_overall.saturating_add(copied),
                overall_total,
            });
        })?;
        overall_copied = overall_copied.saturating_add(entry.size);
        files_written += 1;
        if let Some(started) = file_started {
            let elapsed = started.elapsed();
            let secs = elapsed.as_secs_f64();
            let speed = if secs > 0.1 {
                format!("{}/s", format_bytes((entry.size as f64 / secs) as u64))
            } else {
                "--/s".to_string()
            };
            sink.on_event(ProgressEvent::Log {
                message: format!(
                    "Finished {} ({}) in {} ({speed})",
                    display_name,
                    format_bytes(entry.size),
                    format_duration(elapsed)
                ),
            });
        }
        sink.on_event(ProgressEvent::FileDone {
            name: display_name,
            size: entry.size,
            overall_copied,
            overall_total,
        });
    }

    let answer_files = write_answer_files(dest_root, options.unattend)?;
    for rel in answer_files {
        files_written += 1;
        sink.on_event(ProgressEvent::Log {
            message: format!("Wrote {rel}"),
        });
    }

    Ok(WriteSummary {
        volume_path,
        bytes_written: overall_copied,
        files_written,
        dirs_created,
        split_parts,
        patched_images,
    })
}
