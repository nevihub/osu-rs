//! Embeds `assets/icon.ico` as the exe's icon and a version block (product name, version, licence: what Windows shows
//! under Properties > Details, and what code signing checks): compiles a small .rc with the Windows SDK's `rc.exe` and
//! links the .res into the binary. Neither (with a build warning) when rc.exe is not installed.
use std::path::{Path, PathBuf};

fn main() {
    // The commit the exe was built from (for the diagnostics log); "unknown" outside a git checkout. Release builds only:
    // in dev and test builds a changing hash would rebuild osu-app and all its tests after every commit.
    let release = std::env::var("PROFILE").as_deref() == Ok("release");
    let git = if !release {
        "dev".to_string()
    } else {
        std::process::Command::new("git").args(["rev-parse", "--short=10", "HEAD"]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "unknown".into())
    };
    println!("cargo:rustc-env=OSU_RS_GIT={git}");
    // A new commit changes HEAD (a worktree keeps its own HEAD file; `--git-path` finds it).
    // HEAD itself only names the branch; `logs/HEAD` grows with every commit and checkout.
    for path in ["HEAD", "logs/HEAD"].into_iter().filter(|_| release) {
        if let Some(o) = std::process::Command::new("git").args(["rev-parse", "--git-path", path]).output().ok().filter(|o| o.status.success()) {
            println!("cargo:rerun-if-changed={}", String::from_utf8_lossy(&o.stdout).trim());
        }
    }
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=OSU_RS_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    println!("cargo:rerun-if-env-changed=RC");
    let Some(rc) = std::env::var_os("RC").filter(|rc| !rc.is_empty()).map(PathBuf::from).or_else(find_rc) else {
        println!("cargo:warning=rc.exe not found in the Windows Kits: the exe gets no icon");
        return;
    };
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    if !manifest.join("assets/icon.ico").is_file() {
        println!("cargo:warning=assets/icon.ico is missing (`cargo run -p osu-app --example make_icon` makes it): the exe gets no icon");
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let ico = manifest.join("assets/icon.ico").to_string_lossy().replace('\\', "/");
    let rc_file = out.join("icon.rc");
    let res = out.join("icon.res");
    std::fs::write(&rc_file, format!("1 ICON \"{ico}\"\n{}", version_block(std::env::var("OSU_RS_VERSION").ok().as_deref()))).unwrap();
    let status = std::process::Command::new(&rc).arg("/nologo").arg("/fo").arg(&res).arg(&rc_file).status().expect("run rc.exe");
    assert!(status.success(), "rc.exe failed");
    println!("cargo:rustc-link-arg-bins={}", res.display());
}

/// The VERSIONINFO resource. `version` is the release tag (`YYYY.MMDD.N[-beta]`, stamped by tools/make-pack.py); without one
/// the build is a dev build, numbered 0.0.0.0.
fn version_block(version: Option<&str>) -> String {
    let text = version.unwrap_or("dev");
    let mut nums = [0u16; 4];
    for (n, part) in nums.iter_mut().zip(text.split('-').next().unwrap_or("").split('.')) {
        *n = part.parse().unwrap_or(0);
    }
    let [a, b, c, d] = nums;
    format!(
        "1 VERSIONINFO
FILEVERSION {a},{b},{c},{d}
PRODUCTVERSION {a},{b},{c},{d}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
 BLOCK \"StringFileInfo\"
 BEGIN
  BLOCK \"040904b0\"
  BEGIN
            VALUE \"CompanyName\", \"osu-rs\"
   VALUE \"FileDescription\", \"osu-rs\"
   VALUE \"ProductName\", \"osu-rs\"
            VALUE \"FileVersion\", \"{text}\"
   VALUE \"ProductVersion\", \"{text}\"
   VALUE \"OriginalFilename\", \"osu-rs.exe\"
            VALUE \"LegalCopyright\", \"MIT licence. Unofficial; not affiliated with ppy Pty Ltd.\"
  END
 END
          BLOCK \"VarFileInfo\"
 BEGIN
  VALUE \"Translation\", 0x409, 1200
 END
END
"
    )
}

fn find_rc() -> Option<PathBuf> {
    let kits = Path::new(&std::env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&kits).ok()?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.join("x64/rc.exe").is_file()).collect();
    versions.sort();
    versions.pop().map(|p| p.join("x64/rc.exe"))
}
