// Suppress warnings about `anyhow` going unused; the uses are target-specific.
use anyhow as _;

/// Returns the folder where cargo puts this profile's binaries,
/// e.g. `target/release` or `target/<triple>/release`.
///
/// `OUT_DIR` is `<that folder>/build/<pkg>-<hash>/out`
/// (or `.../build/<pkg>/<hash>/out` in newer cargo).
/// So the folder is the parent of the nearest `build` ancestor.
/// This works wherever the target directory is.
#[cfg(any(windows, target_os = "macos"))]
fn profile_output_dir() -> std::path::PathBuf {
    let out_dir =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    out_dir
        .ancestors()
        .find(|dir| dir.file_name().map_or(false, |name| name == "build"))
        .and_then(|build| build.parent())
        .unwrap_or_else(|| {
            panic!(
                "OUT_DIR {} is not inside a build directory, expected `<profile>/build/.../out`",
                out_dir.display()
            )
        })
        .to_path_buf()
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    experimental_tab_views();

    #[cfg(windows)]
    {
        use anyhow::Context as _;
        use std::io::Write;
        use std::path::Path;
        let repo_dir = std::env::current_dir()
            .ok()
            .and_then(|cwd| cwd.parent().map(|p| p.to_path_buf()))
            .unwrap();
        // Beside the programs, which load them from their own folder.
        let exe_output_dir = profile_output_dir();
        let windows_dir = repo_dir.join("assets").join("windows");

        let conhost_dir = windows_dir.join("conhost");
        for name in &["conpty.dll", "OpenConsole.exe"] {
            let dest_name = exe_output_dir.join(name);
            let src_name = conhost_dir.join(name);

            if !dest_name.exists() {
                let _ = std::fs::create_dir_all(&exe_output_dir);
                std::fs::copy(&src_name, &dest_name)
                    .context(format!(
                        "copy {} -> {}",
                        src_name.display(),
                        dest_name.display()
                    ))
                    .unwrap();
            }
        }

        let angle_dir = windows_dir.join("angle");
        for name in &["libEGL.dll", "libGLESv2.dll"] {
            let dest_name = exe_output_dir.join(name);
            let src_name = angle_dir.join(name);

            if !dest_name.exists() {
                let _ = std::fs::create_dir_all(&exe_output_dir);
                std::fs::copy(&src_name, &dest_name)
                    .context(format!(
                        "copy {} -> {}",
                        src_name.display(),
                        dest_name.display()
                    ))
                    .unwrap();
            }
        }

        {
            let dest_mesa = exe_output_dir.join("mesa");
            let _ = std::fs::create_dir(&dest_mesa);
            let dest_name = dest_mesa.join("opengl32.dll");
            let src_name = windows_dir.join("mesa").join("opengl32.dll");
            if !dest_name.exists() {
                std::fs::copy(&src_name, &dest_name)
                    .context(format!(
                        "copy {} -> {}",
                        src_name.display(),
                        dest_name.display()
                    ))
                    .unwrap();
            }
        }

        // If a file named `.tag` is present, we'll take its contents for the
        // version number that we report in wezterm -h.
        let mut ci_tag = String::new();
        if let Ok(tag) = std::fs::read("../.tag") {
            if let Ok(s) = String::from_utf8(tag) {
                ci_tag = s.trim().to_string();
                println!("cargo:rerun-if-changed=../.tag");
            }
        }
        let version = if ci_tag.is_empty() {
            let mut cmd = std::process::Command::new("git");
            cmd.args(&[
                "-c",
                "core.abbrev=8",
                "show",
                "-s",
                "--format=%cd-%h",
                "--date=format:%Y%m%d-%H%M%S",
            ]);
            if let Ok(output) = cmd.output() {
                if output.status.success() {
                    String::from_utf8_lossy(&output.stdout).trim().to_owned()
                } else {
                    "UNKNOWN".to_owned()
                }
            } else {
                "UNKNOWN".to_owned()
            }
        } else {
            ci_tag
        };

        for var in [
            "BRAND_COMPANY_NAME",
            "BRAND_FILE_DESCRIPTION",
            "BRAND_LEGAL_COPYRIGHT",
            "BRAND_PRODUCT_NAME",
        ] {
            println!("cargo:rerun-if-env-changed={var}");
        }

        let rcfile_name = Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("resource.rc");
        let mut rcfile = std::fs::File::create(&rcfile_name).unwrap();
        println!("cargo:rerun-if-changed=../assets/windows/terminal.ico");
        write!(
            rcfile,
            r#"
#include <winres.h>
// This ID is coupled with code in window/src/os/windows/window.rs
#define IDI_ICON 0x101
1 RT_MANIFEST "{win}\\manifest.manifest"
IDI_ICON ICON "{win}\\terminal.ico"
VS_VERSION_INFO VERSIONINFO
FILEVERSION     1,0,0,0
PRODUCTVERSION  1,0,0,0
FILEFLAGSMASK   VS_FFI_FILEFLAGSMASK
FILEFLAGS       0
FILEOS          VOS__WINDOWS32
FILETYPE        VFT_APP
FILESUBTYPE     VFT2_UNKNOWN
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904E4"
        BEGIN
            VALUE "CompanyName",      "{company}\0"
            VALUE "FileDescription",  "{description}\0"
            VALUE "FileVersion",      "{version}\0"
            VALUE "LegalCopyright",   "{copyright}\0"
            VALUE "InternalName",     "\0"
            VALUE "OriginalFilename", "\0"
            VALUE "ProductName",      "{product}\0"
            VALUE "ProductVersion",   "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1252
    END
END
"#,
            win = windows_dir.display().to_string().replace("\\", "\\\\"),
            version = version,
            // Windows shows FileDescription in Task Manager and ProductName in
            // Explorer's Properties dialog, so leaving upstream's strings here
            // made an installed TGZTerminal introduce itself as WezTerm. These
            // read from the same BRAND_* env vars as wezterm-gui/src/brand.rs so
            // a rebranded build stays consistent; note this only changes
            // metadata, never a file name.
            company = std::env::var("BRAND_COMPANY_NAME")
                .unwrap_or_else(|_| "Tim Grossinger".to_string()),
            description = std::env::var("BRAND_FILE_DESCRIPTION")
                .unwrap_or_else(|_| "TGZTerminal - agent-aware terminal".to_string()),
            copyright = std::env::var("BRAND_LEGAL_COPYRIGHT")
                .unwrap_or_else(|_| { "Tim Grossinger and Wez Furlong, MIT licensed".to_string() }),
            product =
                std::env::var("BRAND_PRODUCT_NAME").unwrap_or_else(|_| "TGZTerminal".to_string()),
        )
        .unwrap();
        drop(rcfile);

        // Obtain MSVC environment so that the rc compiler can find the right headers.
        // https://github.com/nabijaczleweli/rust-embed-resource/issues/11#issuecomment-603655972
        let target = std::env::var("TARGET").unwrap();
        if let Some(tool) = cc::windows_registry::find_tool(target.as_str(), "cl.exe") {
            for (key, value) in tool.env() {
                std::env::set_var(key, value);
            }
        }
        embed_resource::compile(rcfile_name);
    }

    #[cfg(target_os = "macos")]
    {
        use anyhow::Context as _;
        let repo_dir = std::env::current_dir()
            .ok()
            .and_then(|cwd| cwd.parent().map(|p| p.to_path_buf()))
            .unwrap();

        // We need to copy the plist to avoid the UNUserNotificationCenter asserting
        // due to not finding the application bundle
        let src_plist = repo_dir
            .join("assets")
            .join("macos")
            .join("WezTerm.app")
            .join("Contents")
            .join("Info.plist");
        // Beside the program, as a bundle has it beside its executable.
        let dest_plist = profile_output_dir().join("Info.plist");
        println!("cargo:rerun-if-changed=assets/macos/WezTerm.app/Contents/Info.plist");

        std::fs::copy(&src_plist, &dest_plist)
            .context(format!(
                "copy {} -> {}",
                src_plist.display(),
                dest_plist.display()
            ))
            .unwrap();
    }
}

/// Opt-in, local-only experimental tab views. Enabled only when
/// `TGZ_TOWER=1` is set *and* the untracked `tgz-tower/gui` sources are
/// present next to this crate, so CI and release builds never compile it.
fn experimental_tab_views() {
    println!("cargo:rustc-check-cfg=cfg(tgz_tower)");
    println!("cargo:rerun-if-env-changed=TGZ_TOWER");
    if std::env::var("TGZ_TOWER").as_deref() != Ok("1") {
        return;
    }
    let manifest_dir = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let gui_dir = manifest_dir.join("..").join("tgz-tower").join("gui");
    if !gui_dir.join("mod.rs").exists() {
        println!(
            "cargo:warning=TGZ_TOWER=1 but tgz-tower/gui/mod.rs is missing; building without it"
        );
        return;
    }
    println!("cargo:rustc-cfg=tgz_tower");
    println!("cargo:rerun-if-changed={}", gui_dir.display());
    println!("cargo:warning=building with the experimental tgz-tower tab view (TGZ_TOWER=1)");
}
