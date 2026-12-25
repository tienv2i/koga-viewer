//! Workspace build, install, and architecture verification tasks (`cargo xtask <command>`).

mod benchmark;
mod layers;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

struct InstallTarget {
    key: &'static str,
    path: &'static str,
    bin: &'static str,
    label: &'static str,
    desktop: bool,
    icon_svg: Option<&'static str>,
    categories: &'static str,
}

const TARGETS: &[InstallTarget] = &[InstallTarget {
    key: "viewer",
    path: "apps/photon-image-viewer",
    bin: "photon-image-viewer",
    label: "Photon Image Viewer",
    desktop: true,
    icon_svg: Some("assets/icons/photon-image-viewer.svg"),
    categories: "Graphics;Viewer;Photography;",
}];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let res = match cmd {
        "layers" => run_layers(),
        "ci" => run_ci(),
        "install" => run_install(&args[1..], false),
        "install-dev" => run_install(&args[1..], true),
        "uninstall" => run_uninstall(&args[1..]),
        "benchmark" | "benmark" => benchmark::run(&args[1..]),
        _ => {
            eprintln!("usage: cargo xtask <layers|ci|install|install-dev|uninstall|benchmark> [args...]");
            return ExitCode::from(2);
        }
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("xtask failed: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run_layers() -> Result<(), String> {
    let out = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .output()
        .map_err(|e| format!("failed to run cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    let meta: serde_json::Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("invalid metadata JSON: {e}"))?;
    let crates = layers::from_metadata(&meta)?;
    let violations = layers::check(&crates);
    let ui_violations = check_ui_kit_rules()?;
    if violations.is_empty() && ui_violations.is_empty() {
        println!("layers & ui-kit check passed ({} workspace crates)", crates.len());
        return Ok(());
    }
    for v in &violations {
        eprintln!("layer violation: {v}");
    }
    for v in &ui_violations {
        eprintln!("ui-kit violation: {v}");
    }
    Err(format!("{} architecture violation(s) found", violations.len() + ui_violations.len()))
}

fn check_ui_kit_rules() -> Result<Vec<String>, String> {
    let mut violations = Vec::new();
    let forbidden_iced = ["iced::widget::button", "button(", "text_input(", "checkbox("];

    for (dir, patterns) in [("crates/ui-iced/src/components", forbidden_iced.as_slice())] {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs")
                || path.file_name().and_then(|n| n.to_str()) == Some("mod.rs")
            {
                continue;
            }
            let src = std::fs::read_to_string(&path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
            for (line_no, line) in src.lines().enumerate() {
                if let Some(pat) = patterns.iter().find(|&&p| contains_raw_widget(line, p)) {
                    violations.push(format!(
                        "{}:{}: raw widget `{pat}` must live inside kit.rs",
                        path.display(),
                        line_no + 1
                    ));
                }
            }
        }
    }

    for kit_path in ["crates/ui-iced-kit/src/kit.rs", "crates/ui-iced/src/kit.rs"] {
        if let Ok(kit_src) = std::fs::read_to_string(kit_path) {
            for forbidden in ["ViewerState", "LoadedImage", "viewer."] {
                if kit_src.contains(forbidden) {
                    violations.push(format!("{kit_path}: shared kit must stay domain-agnostic (`{forbidden}` found)"));
                }
            }
        }
    }

    Ok(violations)
}

fn contains_raw_widget(line: &str, pat: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") {
        return false;
    }
    if let Some(idx) = line.find(pat) {
        let prev = idx.checked_sub(1).and_then(|i| line.as_bytes().get(i)).copied();
        if pat == "button(" && matches!(prev, Some(b'_' | b':')) {
            return false;
        }
        return true;
    }
    false
}

fn run_ci() -> Result<(), String> {
    run_cmd("cargo", &["fmt", "--all", "--", "--check"])?;
    run_layers()?;
    run_cmd("cargo", &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])?;
    run_cmd("cargo", &["test", "--workspace"])?;
    Ok(())
}

fn run_install(args: &[String], force_dev: bool) -> Result<(), String> {
    let no_desktop = args.iter().any(|a| a == "--no-desktop");
    let dev = force_dev || args.iter().any(|a| a == "--dev" || a == "--debug");
    let keys = parse_targets(args, &["--desktop", "--no-desktop", "--dev", "--debug"])?;
    let bin_dir = cargo_bin_dir()?;

    for key in keys {
        let target = find_target(key)?;
        let mut cmd_args = vec!["install", "--path", target.path, "--locked", "--force", "--target-dir", "target"];
        if dev {
            cmd_args.push("--debug");
        }
        run_cmd("cargo", &cmd_args)?;
        link_local_bin(target, &bin_dir)?;
        if !no_desktop && target.desktop {
            write_desktop_entry(target, &bin_dir)?;
        }
    }
    if !no_desktop {
        refresh_desktop_db();
    }
    Ok(())
}

fn run_uninstall(args: &[String]) -> Result<(), String> {
    let keys = parse_targets(args, &["--desktop", "--no-desktop"])?;
    let bin_dir = cargo_bin_dir()?;

    for key in keys {
        let target = find_target(key)?;
        let bin_path = bin_dir.join(exe_name(target.bin));
        if bin_path.exists() {
            run_cmd("cargo", &["uninstall", target.bin])?;
        } else {
            println!("skip: {} is not installed", target.bin);
        }
        unlink_local_bin(target)?;
        remove_desktop_entry(target)?;
    }
    refresh_desktop_db();
    Ok(())
}

fn parse_targets<'a>(args: &'a [String], flags: &[&str]) -> Result<Vec<&'a str>, String> {
    let selected: Vec<&str> = args.iter().map(String::as_str).filter(|a| !flags.contains(a)).collect();
    if selected.is_empty() || selected.contains(&"all") {
        return Ok(TARGETS.iter().map(|t| t.key).collect());
    }
    Ok(selected)
}

fn find_target(key: &str) -> Result<&'static InstallTarget, String> {
    TARGETS.iter().find(|t| t.key == key).ok_or_else(|| format!("unknown target `{key}` (expected: viewer, all)"))
}

fn cargo_bin_dir() -> Result<PathBuf, String> {
    if let Ok(cargo_home) = std::env::var("CARGO_HOME") {
        return Ok(PathBuf::from(cargo_home).join("bin"));
    }
    let home = std::env::var("HOME").map_err(|_| "HOME is not set".to_string())?;
    Ok(PathBuf::from(home).join(".cargo/bin"))
}

fn exe_name(bin: &str) -> String {
    if cfg!(windows) { format!("{bin}.exe") } else { bin.to_string() }
}

fn remove_desktop_entry(target: &InstallTarget) -> Result<(), String> {
    let Ok(home) = std::env::var("HOME") else {
        return Ok(());
    };
    let path = PathBuf::from(&home).join(".local/share/applications").join(format!("{}.desktop", target.bin));
    if path.exists() {
        std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        println!("removed desktop entry {}", path.display());
    }
    let icon_path =
        PathBuf::from(&home).join(".local/share/icons/hicolor/scalable/apps").join(format!("{}.svg", target.bin));
    if icon_path.exists() {
        std::fs::remove_file(&icon_path).map_err(|e| e.to_string())?;
        println!("removed icon {}", icon_path.display());
    }
    Ok(())
}

fn write_desktop_entry(target: &InstallTarget, bin_dir: &std::path::Path) -> Result<(), String> {
    let home = std::env::var("HOME").map_err(|_| "HOME is not set".to_string())?;
    let dir = PathBuf::from(&home).join(".local/share/applications");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let mut icon_value = "image-x-generic".to_string();
    if let Some(rel_svg) = target.icon_svg {
        let src = PathBuf::from(rel_svg);
        if src.exists() {
            let icon_dir = PathBuf::from(&home).join(".local/share/icons/hicolor/scalable/apps");
            std::fs::create_dir_all(&icon_dir).map_err(|e| e.to_string())?;
            let dst = icon_dir.join(format!("{}.svg", target.bin));
            std::fs::copy(&src, &dst).map_err(|e| e.to_string())?;
            println!("installed icon {}", dst.display());
            icon_value = target.bin.to_string();
        }
    }

    let path = dir.join(format!("{}.desktop", target.bin));
    let full_bin = bin_dir.join(exe_name(target.bin));
    let bin_str = full_bin.display();
    let body = format!(
        "[Desktop Entry]\nType=Application\nName={}\nIcon={}\nStartupWMClass={}\nTryExec={}\nExec={} %f\nTerminal=false\nCategories={}\nMimeType=image/png;image/apng;image/jpeg;image/webp;image/gif;image/bmp;image/x-bmp;image/x-ms-bmp;image/tiff;image/avif;image/avif-sequence;image/heic;image/heic-sequence;image/heif;image/heif-sequence;image/jp2;image/jpx;image/x-jp2-codestream;image/icns;image/x-icns;image/vnd.microsoft.icon;image/x-icon;\n",
        target.label, icon_value, target.bin, bin_str, bin_str, target.categories
    );
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    println!("wrote desktop entry {}", path.display());
    Ok(())
}

fn link_local_bin(target: &InstallTarget, bin_dir: &std::path::Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        let Ok(home) = std::env::var("HOME") else {
            return Ok(());
        };
        let local_bin = PathBuf::from(home).join(".local/bin");
        std::fs::create_dir_all(&local_bin).map_err(|e| e.to_string())?;
        let link = local_bin.join(target.bin);
        if link.symlink_metadata().is_ok() {
            let _ = std::fs::remove_file(&link);
        }
        let src = bin_dir.join(exe_name(target.bin));
        std::os::unix::fs::symlink(&src, &link).map_err(|e| e.to_string())?;
        println!("linked {} -> {}", link.display(), src.display());
    }
    #[cfg(not(unix))]
    {
        let _ = (target, bin_dir);
    }
    Ok(())
}

fn unlink_local_bin(target: &InstallTarget) -> Result<(), String> {
    #[cfg(unix)]
    {
        let Ok(home) = std::env::var("HOME") else {
            return Ok(());
        };
        let link = PathBuf::from(home).join(".local/bin").join(target.bin);
        if link.symlink_metadata().is_ok() {
            std::fs::remove_file(&link).map_err(|e| e.to_string())?;
            println!("removed link {}", link.display());
        }
    }
    #[cfg(not(unix))]
    {
        let _ = target;
    }
    Ok(())
}

fn refresh_desktop_db() {
    let Ok(home) = std::env::var("HOME") else {
        return;
    };
    let dir = PathBuf::from(&home).join(".local/share/applications");
    let _ = Command::new("update-desktop-database").arg(&dir).status();
    let icon_theme = PathBuf::from(&home).join(".local/share/icons/hicolor");
    let _ = Command::new("gtk-update-icon-cache").args(["-f", "-t"]).arg(&icon_theme).status();
}

fn run_cmd(bin: &str, args: &[&str]) -> Result<(), String> {
    println!("+ {bin} {}", args.join(" "));
    let status = Command::new(bin)
        .args(args)
        .env_remove("RUSTUP_TOOLCHAIN")
        .status()
        .map_err(|e| format!("failed to spawn {bin}: {e}"))?;
    if !status.success() {
        return Err(format!("{bin} {} exited with {status}", args.join(" ")));
    }
    Ok(())
}
