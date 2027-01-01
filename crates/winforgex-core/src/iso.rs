use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::{Error, Result};
use crate::plist::{parse_plist, PlistValue};

/// Mounted Windows ISO guard that automatically detaches read-only images on drop.
pub struct MountedSource {
    mount_path: PathBuf,
    dev_entry: Option<String>,
    should_detach: bool,
}

impl MountedSource {
    pub fn open(source_path: &Path) -> Result<Self> {
        if !source_path.exists() {
            return Err(Error::InvalidInput(format!(
                "source path does not exist: {}",
                source_path.display()
            )));
        }
        if source_path.is_dir() {
            return Ok(Self {
                mount_path: source_path.to_path_buf(),
                dev_entry: None,
                should_detach: false,
            });
        }
        let ext = source_path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext != "iso" {
            return Err(Error::InvalidInput(format!(
                "expected an .iso file or directory, got: {}",
                source_path.display()
            )));
        }

        let output = Command::new("/usr/bin/hdiutil")
            .args([
                "attach",
                "-plist",
                "-readonly",
                "-noverify",
                "-noautofsck",
                "-noautoopen",
            ])
            .arg(source_path)
            .output()?;
        if !output.status.success() {
            return Err(Error::CommandFailed {
                program: "hdiutil attach".to_string(),
                status: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            });
        }

        let xml = String::from_utf8_lossy(&output.stdout);
        let plist = parse_plist(&xml)?;
        let entities = plist
            .get("system-entities")
            .and_then(PlistValue::as_array)
            .ok_or_else(|| Error::Plist("missing system-entities in hdiutil output".to_string()))?;

        let mount_entity = entities
            .iter()
            .find(|e| e.get("mount-point").and_then(PlistValue::as_str).is_some())
            .ok_or_else(|| Error::Plist("hdiutil did not return a mount-point".to_string()))?;

        let mount_point = mount_entity
            .get("mount-point")
            .and_then(PlistValue::as_str)
            .unwrap();
        let dev_entry = mount_entity
            .get("dev-entry")
            .and_then(PlistValue::as_str)
            .map(ToString::to_string);

        Ok(Self {
            mount_path: PathBuf::from(mount_point),
            dev_entry,
            should_detach: true,
        })
    }

    pub fn path(&self) -> &Path {
        &self.mount_path
    }

    pub fn is_mounted_iso(&self) -> bool {
        self.should_detach
    }

    pub fn detach(mut self) {
        self.detach_inner();
    }

    fn detach_inner(&mut self) {
        if !self.should_detach {
            return;
        }
        self.should_detach = false;
        let target = self
            .dev_entry
            .as_deref()
            .unwrap_or_else(|| self.mount_path.to_str().unwrap_or(""));
        if target.is_empty() {
            return;
        }
        let _ = Command::new("/usr/bin/hdiutil")
            .args(["detach", target, "-quiet"])
            .output();
    }
}

impl Drop for MountedSource {
    fn drop(&mut self) {
        self.detach_inner();
    }
}
