use std::fs;
use std::path::{Path, PathBuf};

use crate::disk::Filesystem;
use crate::error::Result;
use crate::wim::{inspect_wim, plan_split, WimInfo, DEFAULT_SWM_MAX_PART_SIZE, FAT32_MAX_FILE_SIZE};

#[derive(Clone, Debug)]
pub struct SourceEntry {
    pub relative_path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub is_install_image: bool,
}

#[derive(Clone, Debug)]
pub struct InstallImagePlan {
    pub relative_path: PathBuf,
    pub source_size: u64,
    pub requires_split: bool,
    pub split_part_count: usize,
    pub patch_in_memory: bool,
    pub wim_info: Option<WimInfo>,
}

#[derive(Clone, Debug)]
pub struct WritePlan {
    pub source_root: PathBuf,
    pub filesystem: Filesystem,
    pub entries: Vec<SourceEntry>,
    pub total_bytes: u64,
    pub dir_count: usize,
    pub file_count: usize,
    pub install_image: Option<InstallImagePlan>,
    pub has_efi_bootloader: bool,
}

pub fn build_write_plan(
    source_root: &Path,
    filesystem: Filesystem,
    patch_win11: bool,
) -> Result<WritePlan> {
    let mut entries = Vec::new();
    scan_recursive(source_root, source_root, &mut entries)?;

    let mut total_bytes = 0u64;
    let mut dir_count = 0usize;
    let mut file_count = 0usize;
    let mut has_efi_bootloader = false;
    let mut install_image = None;

    for entry in &entries {
        if entry.is_dir {
            dir_count += 1;
            continue;
        }
        file_count += 1;
        total_bytes = total_bytes.saturating_add(entry.size);

        let rel_lower = entry.relative_path.to_string_lossy().to_ascii_lowercase();
        if !has_efi_bootloader
            && rel_lower.starts_with("efi/boot/boot")
            && rel_lower.ends_with(".efi")
        {
            has_efi_bootloader = true;
        }

        if entry.is_install_image && install_image.is_none() {
            let abs = source_root.join(&entry.relative_path);
            let ext = entry
                .relative_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let requires_split =
                filesystem == Filesystem::Fat32 && entry.size > FAT32_MAX_FILE_SIZE;
            let wim_info = if ext == "wim" || requires_split || patch_win11 {
                Some(inspect_wim(&abs)?)
            } else {
                None
            };
            let split_part_count = if requires_split {
                let info = wim_info.as_ref().unwrap();
                plan_split(info, DEFAULT_SWM_MAX_PART_SIZE)?.part_count
            } else {
                1
            };
            let patch_in_memory = patch_win11 && wim_info.as_ref().is_some_and(|w| !w.is_solid());

            install_image = Some(InstallImagePlan {
                relative_path: entry.relative_path.clone(),
                source_size: entry.size,
                requires_split,
                split_part_count,
                patch_in_memory,
                wim_info,
            });
        }
    }

    Ok(WritePlan {
        source_root: source_root.to_path_buf(),
        filesystem,
        entries,
        total_bytes,
        dir_count,
        file_count,
        install_image,
        has_efi_bootloader,
    })
}

fn scan_recursive(root: &Path, current: &Path, out: &mut Vec<SourceEntry>) -> Result<()> {
    let mut children: Vec<_> = fs::read_dir(current)?.collect::<std::io::Result<_>>()?;
    children.sort_by_key(|e| e.file_name());

    for entry in children {
        let path = entry.path();
        let file_type = entry.file_type()?;
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_path_buf();
        if file_type.is_dir() {
            out.push(SourceEntry {
                relative_path: rel,
                is_dir: true,
                size: 0,
                is_install_image: false,
            });
            scan_recursive(root, &path, out)?;
        } else if file_type.is_file() {
            let size = entry.metadata()?.len();
            let name_lower = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let is_install_image = name_lower == "install.wim" || name_lower == "install.esd";
            out.push(SourceEntry {
                relative_path: rel,
                is_dir: false,
                size,
                is_install_image,
            });
        }
    }
    Ok(())
}
