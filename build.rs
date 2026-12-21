fn main() {
    println!("cargo:rerun-if-changed=assets/favicon.ico");

    #[cfg(windows)]
    {
        use std::path::Path;
        use std::process::Command;

        let icon = Path::new("assets/favicon.ico")
            .canonicalize()
            .expect("assets/favicon.ico not found");
        let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR not set");
        let rc_path = Path::new(&out_dir).join("icon.rc");
        let res_path = Path::new(&out_dir).join("icon.res");

        let rc = format!("1 ICON \"{}\"\n", icon.display().to_string().replace('\\', "\\\\"));
        std::fs::write(&rc_path, rc).expect("failed to write icon.rc");

        let windres = std::env::var_os("WINDRES").unwrap_or_else(|| "windres".into());
        let result = Command::new(&windres)
            .arg("-i")
            .arg(&rc_path)
            .arg("-o")
            .arg(&res_path)
            .arg("-O")
            .arg("coff")
            .status();

        match result {
            Ok(status) if status.success() => {
                println!(
                    "cargo:rustc-link-arg-bin=tvbox_helper_gui={}",
                    res_path.display()
                );
            }
            _ => println!("cargo:warning=windres unavailable; exe icon not embedded"),
        }
    }
}
