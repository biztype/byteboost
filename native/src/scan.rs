//! Scanning finished downloads: with Windows Defender's command-line scanner (MpCmdRun) on
//! Windows, or ClamAV (clamdscan / clamscan) on Linux. Defender handles any threat it finds
//! as usual (removing or quarantining the file); ClamAV only reports. ByteBoost shows the verdict.

use crate::model::ScanState;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A virus scanner on this computer.
pub enum Scanner {
    Defender(PathBuf),
    ClamAv(PathBuf),
}

impl Scanner {
    /// The scanner this system has, if any.
    pub fn find() -> Option<Self> {
        if cfg!(windows) {
            return find_defender().map(Scanner::Defender);
        }
        // clamdscan uses the running ClamAV service (fast); clamscan loads the database itself.
        crate::video::find("clamdscan").or_else(|| crate::video::find("clamscan")).map(Scanner::ClamAv)
    }

    /// Scans a file or folder; blocks until the scan is done.
    pub fn scan(&self, target: &Path) -> ScanState {
        match self {
            Scanner::Defender(defender) => scan(defender, target),
            Scanner::ClamAv(clam) => {
                let mut command = Command::new(clam);
                if clam.file_stem().is_some_and(|stem| stem == "clamdscan") {
                    command.arg("--fdpass");
                }
                command.args(["--no-summary", "--infected"]).arg(target).stdin(Stdio::null());
                match command.output() {
                    Ok(output) => clamav_verdict(output.status.code(), &(String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr))),
                    Err(error) => ScanState::Skipped(format!("Couldn't run ClamAV: {error}")),
                }
            }
        }
    }

    /// What the user is told when a threat turns up.
    pub fn threat_note(&self, threat: &str) -> String {
        match self {
            Scanner::Defender(_) => format!("Windows Defender found {threat} and removed or quarantined the file."),
            Scanner::ClamAv(_) => format!("ClamAV found {threat} in this file. Delete it unless you're sure it's safe."),
        }
    }
}

/// ClamAV: exit 0 = clean, 1 = found ("path: Name FOUND"), 2 = error.
pub fn clamav_verdict(code: Option<i32>, output: &str) -> ScanState {
    match code {
        Some(0) => ScanState::Clean,
        Some(1) => ScanState::Threat(
            output
                .lines()
                .find_map(|line| line.trim().strip_suffix(" FOUND").and_then(|rest| rest.rsplit_once(": ")).map(|(_, name)| name.trim().to_owned()))
                .unwrap_or_else(|| "unnamed threat".into()),
        ),
        _ => {
            let reason = output.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("ClamAV didn't finish the scan.");
            ScanState::Skipped(reason.chars().take(160).collect())
        }
    }
}

/// The newest Defender scanner: the platform folder (kept up to date by Windows Update),
/// otherwise the copy in Program Files.
pub fn find_defender() -> Option<PathBuf> {
    let platform = std::env::var_os("ProgramData").map(|data| PathBuf::from(data).join("Microsoft").join("Windows Defender").join("Platform"));
    let mut versions: Vec<PathBuf> = platform
        .and_then(|folder| std::fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("MpCmdRun.exe"))
        .filter(|path| path.is_file())
        .collect();
    versions.sort();
    versions.pop().or_else(|| {
        let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from)?;
        Some(program_files.join("Windows Defender").join("MpCmdRun.exe")).filter(|path| path.is_file())
    })
}

/// Turns MpCmdRun's exit code and output into a verdict.
pub fn verdict(code: Option<i32>, output: &str) -> ScanState {
    match code {
        Some(0) => ScanState::Clean,
        Some(2) => {
            let threat = output
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.trim().eq_ignore_ascii_case("Threat").then(|| value.trim().to_owned())
                })
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "unnamed threat".into());
            ScanState::Threat(threat)
        }
        _ => {
            let reason = output.lines().map(str::trim).filter(|l| !l.is_empty()).last().unwrap_or("Windows Defender didn't finish the scan.");
            ScanState::Skipped(reason.chars().take(160).collect())
        }
    }
}

/// Scans a file or folder; blocks until Defender is done.
pub fn scan(defender: &Path, target: &Path) -> ScanState {
    let mut command = Command::new(defender);
    command
        .args(["-Scan", "-ScanType", "3", "-File"])
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    match command.output() {
        Ok(output) => verdict(output.status.code(), &(String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr))),
        Err(error) => ScanState::Skipped(format!("Couldn't run Windows Defender: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_defender_verdicts() {
        assert_eq!(verdict(Some(0), "Scan starting...\nScan finished.\nScanning C:\\x.zip found no threats."), ScanState::Clean);
        let found = "Scan starting...\nScan finished.\nScanning C:\\x.zip found 1 threats.\n\n<===========================LIST OF DETECTED THREATS==========================>\n----------------------------- Threat information ------------------------------\nThreat                  : Virus:DOS/EICAR_Test_File\nResources               : 1 total\n    file                : C:\\x.zip";
        assert_eq!(verdict(Some(2), found), ScanState::Threat("Virus:DOS/EICAR_Test_File".into()));
        assert!(matches!(verdict(Some(1), "CmdTool: Failed with hr = 0x80508023."), ScanState::Skipped(reason) if reason.contains("0x80508023")));
    }

    #[test]
    fn reads_clamav_verdicts() {
        assert_eq!(clamav_verdict(Some(0), ""), ScanState::Clean);
        assert_eq!(clamav_verdict(Some(1), "/home/me/Downloads/x: 1.zip: Win.Test.EICAR_HDB-1 FOUND\n"), ScanState::Threat("Win.Test.EICAR_HDB-1".into()));
        assert!(matches!(clamav_verdict(Some(2), "ERROR: Can't open file or directory"), ScanState::Skipped(reason) if reason.contains("Can't open")));
    }

    /// Scans a harmless file with the real Defender, where it is installed.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn real_scan_of_a_clean_file() {
        let defender = find_defender().expect("Windows Defender's scanner");
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "just some text").unwrap();
        let started = std::time::Instant::now();
        let result = scan(&defender, &file);
        println!("{} -> {result:?} in {:?}", defender.display(), started.elapsed());
        assert_eq!(result, ScanState::Clean);
    }
}
