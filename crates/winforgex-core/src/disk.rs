use std::process::Command;

use crate::error::{Error, Result};
use crate::plist::{parse_plist, PlistValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filesystem {
    Fat32,
    ExFat,
}

impl Filesystem {
    pub fn diskutil_name(self) -> &'static str {
        match self {
            Filesystem::Fat32 => "MS-DOS FAT32",
            Filesystem::ExFat => "ExFAT",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Filesystem::Fat32 => "FAT32",
            Filesystem::ExFat => "ExFAT",
        }
    }

    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fat32" | "ms-dos" | "msdos" => Ok(Filesystem::Fat32),
            "exfat" => Ok(Filesystem::ExFat),
            other => Err(Error::InvalidInput(format!(
                "unsupported filesystem '{other}' (expected fat32 or exfat)"
            ))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskInfo {
    pub bsd_name: String,
    pub size_bytes: u64,
    pub media_name: String,
    pub protocol: String,
    pub is_internal: bool,
    pub is_writable: bool,
    pub is_whole: bool,
    pub is_virtual: bool,
    pub disk_uuid: Option<String>,
}

impl DiskInfo {
    pub fn dev_path(&self) -> String {
        format!("/dev/{}", self.bsd_name)
    }

    pub fn display_name(&self) -> String {
        let label = if self.media_name.trim().is_empty() {
            "USB Drive"
        } else {
            self.media_name.trim()
        };
        format!(
            "{} [{}] ({})",
            label,
            crate::progress::format_bytes(self.size_bytes),
            self.bsd_name
        )
    }
}

pub fn list_target_disks(include_internal: bool) -> Result<Vec<DiskInfo>> {
    let output = Command::new("/usr/sbin/diskutil")
        .args(["list", "-plist"])
        .output()?;
    if !output.status.success() {
        return Err(Error::CommandFailed {
            program: "diskutil list".to_string(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }
    let xml = String::from_utf8_lossy(&output.stdout);
    let plist = parse_plist(&xml)?;
    let whole_names = plist
        .get("WholeDisks")
        .and_then(PlistValue::as_array)
        .ok_or_else(|| Error::Plist("missing WholeDisks array".to_string()))?;

    let mut disks = Vec::new();
    for item in whole_names {
        let Some(name) = item.as_str() else {
            continue;
        };
        let Ok(info) = disk_info(name) else {
            continue;
        };
        if !info.is_whole || !info.is_writable {
            continue;
        }
        if !include_internal && (info.is_internal || info.is_virtual) {
            continue;
        }
        disks.push(info);
    }

    disks.sort_by(|a, b| natural_disk_cmp(&a.bsd_name, &b.bsd_name));
    Ok(disks)
}

pub fn disk_info(bsd_name: &str) -> Result<DiskInfo> {
    let normalized = normalize_bsd_name(bsd_name)?;
    let output = Command::new("/usr/sbin/diskutil")
        .args(["info", "-plist", &normalized])
        .output()?;
    if !output.status.success() {
        return Err(Error::CommandFailed {
            program: format!("diskutil info {normalized}"),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }
    let xml = String::from_utf8_lossy(&output.stdout);
    let plist = parse_plist(&xml)?;

    let size_bytes = plist
        .get("TotalSize")
        .or_else(|| plist.get("Size"))
        .and_then(PlistValue::as_u64)
        .unwrap_or(0);
    let media_name = plist
        .get("MediaName")
        .and_then(PlistValue::as_str)
        .unwrap_or("")
        .to_string();
    let protocol = plist
        .get("BusProtocol")
        .and_then(PlistValue::as_str)
        .unwrap_or("")
        .to_string();
    let is_internal = plist
        .get("Internal")
        .and_then(PlistValue::as_bool)
        .unwrap_or(false);
    let is_writable = plist
        .get("Writable")
        .or_else(|| plist.get("WritableMedia"))
        .and_then(PlistValue::as_bool)
        .unwrap_or(false);
    let is_whole = plist
        .get("WholeDisk")
        .and_then(PlistValue::as_bool)
        .unwrap_or(false);
    let is_virtual = plist
        .get("VirtualOrPhysical")
        .and_then(PlistValue::as_str)
        .map(|v| v.eq_ignore_ascii_case("virtual"))
        .unwrap_or(false);
    let disk_uuid = plist
        .get("DiskUUID")
        .and_then(PlistValue::as_str)
        .map(ToString::to_string);

    Ok(DiskInfo {
        bsd_name: normalized,
        size_bytes,
        media_name,
        protocol,
        is_internal,
        is_writable,
        is_whole,
        is_virtual,
        disk_uuid,
    })
}

pub fn verify_disk_unchanged(expected: &DiskInfo) -> Result<DiskInfo> {
    let current = disk_info(&expected.bsd_name)?;
    if current.size_bytes != expected.size_bytes {
        return Err(Error::DiskChanged(format!(
            "{} size changed from {} to {}",
            expected.bsd_name, expected.size_bytes, current.size_bytes
        )));
    }
    if current.media_name != expected.media_name {
        return Err(Error::DiskChanged(format!(
            "{} model changed from '{}' to '{}'",
            expected.bsd_name, expected.media_name, current.media_name
        )));
    }
    if let (Some(a), Some(b)) = (&expected.disk_uuid, &current.disk_uuid) {
        if a != b {
            return Err(Error::DiskChanged(format!(
                "{} UUID changed",
                expected.bsd_name
            )));
        }
    }
    if !current.is_whole || !current.is_writable {
        return Err(Error::DiskChanged(format!(
            "{} is no longer a writable whole disk",
            expected.bsd_name
        )));
    }
    Ok(current)
}

pub fn erase_disk_mbr(disk: &DiskInfo, filesystem: Filesystem, volume_name: &str) -> Result<String> {
    verify_disk_unchanged(disk)?;
    let output = Command::new("/usr/sbin/diskutil")
        .args([
            "eraseDisk",
            filesystem.diskutil_name(),
            volume_name,
            "MBR",
            &disk.bsd_name,
        ])
        .output()?;
    if !output.status.success() {
        return Err(Error::CommandFailed {
            program: format!("diskutil eraseDisk {}", disk.bsd_name),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
        });
    }
    Ok(format!("/Volumes/{volume_name}"))
}

pub fn eject_disk(bsd_name: &str) -> Result<()> {
    let normalized = normalize_bsd_name(bsd_name)?;
    let _ = Command::new("/bin/sync").status();
    let output = Command::new("/usr/sbin/diskutil")
        .args(["eject", &normalized])
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() {
            stderr
        } else {
            stdout
        };
        return Err(Error::CommandFailed {
            program: format!("diskutil eject {normalized}"),
            status: output.status.code(),
            stderr: detail,
        });
    }
    Ok(())
}

pub fn normalize_bsd_name(raw: &str) -> Result<String> {
    let trimmed = raw
        .trim()
        .strip_prefix("/dev/")
        .unwrap_or(raw.trim());
    if !trimmed.starts_with("disk")
        || trimmed.len() <= 4
        || !trimmed[4..].bytes().all(|b| b.is_ascii_digit() || b == b's')
    {
        return Err(Error::InvalidInput(format!(
            "invalid macOS disk identifier '{raw}' (expected e.g. disk4 or /dev/disk4)"
        )));
    }
    Ok(trimmed.to_string())
}

fn natural_disk_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let num_a = a.strip_prefix("disk").and_then(|s| s.parse::<u64>().ok());
    let num_b = b.strip_prefix("disk").and_then(|s| s.parse::<u64>().ok());
    match (num_a, num_b) {
        (Some(x), Some(y)) => x.cmp(&y),
        _ => a.cmp(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_disk_names() {
        assert_eq!(normalize_bsd_name("disk4").unwrap(), "disk4");
        assert_eq!(normalize_bsd_name("/dev/disk12").unwrap(), "disk12");
        assert!(normalize_bsd_name("sda").is_err());
    }

    #[test]
    fn sorts_disk_numbers_naturally() {
        let mut names = vec!["disk10", "disk2", "disk3"];
        names.sort_by(|a, b| natural_disk_cmp(a, b));
        assert_eq!(names, vec!["disk2", "disk3", "disk10"]);
    }
}
