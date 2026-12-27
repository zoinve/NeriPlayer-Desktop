fn main() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    println!("cargo:rustc-env=NERI_BUILD_TIME={stamp}");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    #[cfg(windows)]
    if std::env::var("TARGET").unwrap().ends_with("windows-msvc") {
        use std::{path::PathBuf, process::Command};
        println!("cargo:rerun-if-changed=../../src-tauri/icons/icon.ico");
        let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let resource = out.join("player.res");
        let rc = out.join("player.rc");
        let mut source = String::from("1 ICON \"../../src-tauri/icons/icon.ico\"\n");
        source.push_str(
            r#"1 VERSIONINFO
FILEVERSION 0,1,0,0
PRODUCTVERSION 0,1,0,0
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "NeriPlayer Native"
      VALUE "FileVersion", "0.1.0"
      VALUE "ProductName", "NeriPlayer"
      VALUE "ProductVersion", "0.1.0"
      VALUE "OriginalFilename", "NeriPlayer.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        );
        std::fs::write(&rc, source).unwrap();
        assert!(
            Command::new("rc.exe")
                .args(["/nologo", "/fo"])
                .arg(&resource)
                .arg(rc)
                .status()
                .unwrap()
                .success()
        );
        println!(
            "cargo:rustc-link-arg-bin=neri-gpui-probe={}",
            resource.display()
        );
    }
}
