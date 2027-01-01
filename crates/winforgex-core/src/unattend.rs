use std::fs;
use std::path::Path;

use crate::error::Result;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnattendOptions {
    /// Adds LabConfig registry keys in windowsPE to bypass TPM/RAM/SecureBoot checks.
    pub bypass_win11_hw: bool,
    /// Sets BypassNRO=1 and hides online account screens so an offline local account is used.
    pub bypass_msa: bool,
    /// Sets ProtectYourPC=3 and AllowTelemetry=0 to disable optional tracking and diagnostics.
    pub disable_telemetry: bool,
    /// Skips EULA, OEM registration, and Wi-Fi prompt screens during OOBE.
    pub skip_oobe: bool,
    /// Writes `sources/ei.cfg` so Setup lets the user choose any edition regardless of BIOS OEM key.
    pub unlock_editions: bool,
}

impl UnattendOptions {
    pub fn needs_autounattend_xml(self) -> bool {
        self.bypass_win11_hw || self.bypass_msa || self.disable_telemetry || self.skip_oobe
    }
}

pub fn generate_ei_cfg() -> &'static str {
    "[Channel]\r\nRetail\r\n[VL]\r\n0\r\n"
}

pub fn generate_autounattend_xml(opts: UnattendOptions) -> Option<String> {
    if !opts.needs_autounattend_xml() {
        return None;
    }

    let mut xml = String::with_capacity(2048);
    xml.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n");
    xml.push_str("<unattend xmlns=\"urn:schemas-microsoft-com:unattend\">\r\n");

    if opts.bypass_win11_hw {
        xml.push_str("  <settings pass=\"windowsPE\">\r\n");
        xml.push_str("    <component name=\"Microsoft-Windows-Setup\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">\r\n");
        xml.push_str("      <RunSynchronous>\r\n");
        for (order, name) in [
            (1, "BypassTPMCheck"),
            (2, "BypassSecureBootCheck"),
            (3, "BypassRAMCheck"),
            (4, "BypassCPUCheck"),
            (5, "BypassStorageCheck"),
            (6, "BypassDiskCheck"),
        ] {
            xml.push_str("        <RunSynchronousCommand wcm:action=\"add\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\r\n");
            xml.push_str(&format!("          <Order>{order}</Order>\r\n"));
            xml.push_str(&format!(
                "          <Path>cmd.exe /c reg add HKLM\\SYSTEM\\Setup\\LabConfig /v {name} /t REG_DWORD /d 1 /f</Path>\r\n"
            ));
            xml.push_str("        </RunSynchronousCommand>\r\n");
        }
        xml.push_str("        <RunSynchronousCommand wcm:action=\"add\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\r\n");
        xml.push_str("          <Order>7</Order>\r\n");
        xml.push_str("          <Path>cmd.exe /c reg add HKLM\\SYSTEM\\Setup\\MoSetup /v AllowUpgradesWithUnsupportedTPMOrCPU /t REG_DWORD /d 1 /f</Path>\r\n");
        xml.push_str("        </RunSynchronousCommand>\r\n");
        xml.push_str("      </RunSynchronous>\r\n");
        xml.push_str("    </component>\r\n");
        xml.push_str("  </settings>\r\n");
    }

    if opts.bypass_msa || opts.disable_telemetry {
        xml.push_str("  <settings pass=\"specialize\">\r\n");
        xml.push_str("    <component name=\"Microsoft-Windows-Deployment\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">\r\n");
        xml.push_str("      <RunSynchronous>\r\n");
        let mut order = 1u32;
        if opts.bypass_msa {
            xml.push_str("        <RunSynchronousCommand wcm:action=\"add\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\r\n");
            xml.push_str(&format!("          <Order>{order}</Order>\r\n"));
            xml.push_str("          <Path>reg add \"HKLM\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\OOBE\" /v BypassNRO /t REG_DWORD /d 1 /f</Path>\r\n");
            xml.push_str("        </RunSynchronousCommand>\r\n");
            order += 1;
        }
        if opts.disable_telemetry {
            xml.push_str("        <RunSynchronousCommand wcm:action=\"add\" xmlns:wcm=\"http://schemas.microsoft.com/WMIConfig/2002/State\">\r\n");
            xml.push_str(&format!("          <Order>{order}</Order>\r\n"));
            xml.push_str("          <Path>reg add \"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection\" /v AllowTelemetry /t REG_DWORD /d 0 /f</Path>\r\n");
            xml.push_str("        </RunSynchronousCommand>\r\n");
        }
        xml.push_str("      </RunSynchronous>\r\n");
        xml.push_str("    </component>\r\n");
        xml.push_str("  </settings>\r\n");
    }

    if opts.bypass_msa || opts.disable_telemetry || opts.skip_oobe {
        xml.push_str("  <settings pass=\"oobeSystem\">\r\n");
        xml.push_str("    <component name=\"Microsoft-Windows-Shell-Setup\" processorArchitecture=\"amd64\" publicKeyToken=\"31bf3856ad364e35\" language=\"neutral\" versionScope=\"nonSxS\">\r\n");
        xml.push_str("      <OOBE>\r\n");
        if opts.skip_oobe {
            xml.push_str("        <HideEULAPage>true</HideEULAPage>\r\n");
            xml.push_str("        <HideOEMRegistrationScreen>true</HideOEMRegistrationScreen>\r\n");
            xml.push_str("        <HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>\r\n");
        }
        if opts.bypass_msa {
            xml.push_str("        <HideOnlineAccountScreens>true</HideOnlineAccountScreens>\r\n");
        }
        if opts.disable_telemetry {
            xml.push_str("        <ProtectYourPC>3</ProtectYourPC>\r\n");
        }
        xml.push_str("      </OOBE>\r\n");
        xml.push_str("    </component>\r\n");
        xml.push_str("  </settings>\r\n");
    }

    xml.push_str("</unattend>\r\n");
    Some(xml)
}

/// Writes requested `autounattend.xml` and/or `sources/ei.cfg` files onto the target USB root.
/// Returns the list of relative paths written.
pub fn write_answer_files(dest_root: &Path, opts: UnattendOptions) -> Result<Vec<&'static str>> {
    let mut written = Vec::new();
    if let Some(xml) = generate_autounattend_xml(opts) {
        fs::write(dest_root.join("autounattend.xml"), xml.as_bytes())?;
        written.push("autounattend.xml");
    }
    if opts.unlock_editions {
        let sources = dest_root.join("sources");
        fs::create_dir_all(&sources)?;
        fs::write(sources.join("ei.cfg"), generate_ei_cfg().as_bytes())?;
        written.push("sources/ei.cfg");
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_none_when_no_unattend_flags_enabled() {
        let opts = UnattendOptions::default();
        assert!(generate_autounattend_xml(opts).is_none());
    }

    #[test]
    fn generates_xml_for_all_privacy_and_bypass_flags() {
        let opts = UnattendOptions {
            bypass_win11_hw: true,
            bypass_msa: true,
            disable_telemetry: true,
            skip_oobe: true,
            unlock_editions: true,
        };
        let xml = generate_autounattend_xml(opts).unwrap();
        assert!(xml.contains("BypassTPMCheck"));
        assert!(xml.contains("BypassSecureBootCheck"));
        assert!(xml.contains("BypassStorageCheck"));
        assert!(xml.contains("BypassDiskCheck"));
        assert!(xml.contains("AllowUpgradesWithUnsupportedTPMOrCPU"));
        assert!(xml.contains("BypassNRO"));
        assert!(xml.contains("HideOnlineAccountScreens"));
        assert!(xml.contains("AllowTelemetry"));
        assert!(xml.contains("<ProtectYourPC>3</ProtectYourPC>"));
        assert!(xml.contains("<HideEULAPage>true</HideEULAPage>"));
        assert!(xml.contains("<HideWirelessSetupInOOBE>true</HideWirelessSetupInOOBE>"));
    }

    #[test]
    fn writes_only_requested_files() {
        let dir = std::env::temp_dir().join(format!(
            "winforgex-unattend-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let written = write_answer_files(
            &dir,
            UnattendOptions {
                unlock_editions: true,
                bypass_msa: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(written, vec!["autounattend.xml", "sources/ei.cfg"]);
        assert!(dir.join("autounattend.xml").exists());
        assert_eq!(
            fs::read_to_string(dir.join("sources/ei.cfg")).unwrap(),
            "[Channel]\r\nRetail\r\n[VL]\r\n0\r\n"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
