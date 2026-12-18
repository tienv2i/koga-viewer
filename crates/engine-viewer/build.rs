use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git").args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // HEAD changes on checkout, the branch ref changes on commit. Resolve both for worktrees.
    for name in [Some("HEAD".to_owned()), git(&["symbolic-ref", "-q", "HEAD"])].into_iter().flatten() {
        if let Some(path) = git(&["rev-parse", "--git-path", &name]) {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    let version = env!("CARGO_PKG_VERSION");
    let build = git(&["rev-parse", "--verify", "HEAD"])
        .and_then(|sha| sha.get(..8).map(|id| format!("{version}+{id}")))
        .unwrap_or_else(|| version.to_owned());
    println!("cargo:rustc-env=KOGA_BUILD_VERSION={build}");
}
