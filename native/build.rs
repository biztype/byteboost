//! Embeds the app icon and version details into the Windows executable.
//!
//! Uses the Windows SDK resource compiler (rc.exe). If it can't be found the
//! build still succeeds, just without the icon and file details.

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/byteboost.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/byteboost.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = manifest.join("assets").join("byteboost.ico");
    let app_manifest = manifest.join("assets").join("byteboost.manifest");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let numbers: Vec<u16> = version
        .split(['.', '-', '+'])
        .take(3)
        .map(|part| part.parse().unwrap_or(0))
        .collect();
    let (major, minor, patch) = (numbers[0], numbers.get(1).copied().unwrap_or(0), numbers.get(2).copied().unwrap_or(0));

    let script = format!(
        r#"#include <winver.h>
1 ICON "{icon}"
1 24 "{app_manifest}"
VS_VERSION_INFO VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS VOS_NT_WINDOWS32
FILETYPE VFT_APP
FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "ByteBoost"
      VALUE "FileDescription", "ByteBoost download manager"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "ByteBoost"
      VALUE "LegalCopyright", "Copyright (C) 2026 ByteBoost"
      VALUE "OriginalFilename", "ByteBoost.exe"
      VALUE "ProductName", "ByteBoost"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        icon = icon.display().to_string().replace('\\', "\\\\"),
        app_manifest = app_manifest.display().to_string().replace('\\', "\\\\"),
    );
    let rc_file = out.join("parcel.rc");
    let res_file = out.join("parcel.res");
    std::fs::write(&rc_file, script).unwrap();

    let Some(compiler) = find_rc() else {
        println!("cargo:warning=rc.exe not found; building without the app icon and file details");
        return;
    };
    let mut command = Command::new(&compiler);
    command.arg("/nologo").arg("/fo").arg(&res_file);
    // winver.h lives in the SDK's um include folder next to the bin folder rc.exe came from.
    for include in sdk_includes(&compiler) {
        command.arg("/I").arg(include);
    }
    match command.arg(&rc_file).status() {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg-bins={}", res_file.display());
            // Our resource carries the app manifest; stop the linker adding its own.
            println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
        }
        other => println!("cargo:warning=rc.exe failed ({other:?}); building without the app icon"),
    }
}

/// rc.exe from PATH (set by the Visual Studio developer prompt) or the newest Windows 10/11 SDK.
fn find_rc() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PATH") {
        for folder in std::env::split_paths(&path) {
            let candidate = folder.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(kits)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("x64").join("rc.exe"))
        .filter(|candidate| candidate.is_file())
        .collect();
    versions.sort();
    versions.pop()
}

fn sdk_includes(compiler: &Path) -> Vec<PathBuf> {
    // ...\Windows Kits\10\bin\<version>\x64\rc.exe -> ...\Windows Kits\10\Include\<version>\{um,shared}
    let Some(version_dir) = compiler.parent().and_then(Path::parent) else {
        return Vec::new();
    };
    let (Some(version), Some(root)) = (version_dir.file_name(), version_dir.parent().and_then(Path::parent)) else {
        return Vec::new();
    };
    ["um", "shared"]
        .iter()
        .map(|part| root.join("Include").join(version).join(part))
        .filter(|path| path.is_dir())
        .collect()
}
