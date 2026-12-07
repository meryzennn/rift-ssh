use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellKind {
    PowerShell7,
    WindowsPowerShell,
    Cmd,
    GitBash,
    WslDistro,
    Zsh,
    Bash,
    Fish,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellProfile {
    pub id: String,
    pub label: String,
    pub kind: ShellKind,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub is_default: bool,
}

pub trait ShellDetector {
    fn detect(&self) -> Vec<ShellProfile>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct NativeShellDetector;

impl ShellDetector for NativeShellDetector {
    fn detect(&self) -> Vec<ShellProfile> {
        let mut shells = detect_os_shells();
        ensure_single_default(&mut shells);
        shells
    }
}

pub fn detect_shells() -> Vec<ShellProfile> {
    NativeShellDetector.detect()
}

pub fn default_shell() -> Option<ShellProfile> {
    let shells = detect_shells();
    shells
        .iter()
        .find(|s| s.is_default)
        .cloned()
        .or_else(|| shells.into_iter().next())
}

/// Parses `wsl.exe -l -q` output, handling UTF-16LE (with or without BOM) and UTF-8.
pub fn parse_wsl_distro_list(raw: &[u8]) -> Vec<String> {
    if raw.is_empty() {
        return Vec::new();
    }

    let decoded = if raw.starts_with(&[0xFF, 0xFE]) {
        decode_utf16le(&raw[2..])
    } else if raw.len() >= 2
        && raw.len().is_multiple_of(2)
        && raw.as_chunks::<2>().0.iter().any(|pair| pair[1] == 0)
    {
        decode_utf16le(raw)
    } else {
        String::from_utf8_lossy(raw).into_owned()
    };

    let mut seen = HashSet::new();
    let mut distros = Vec::new();
    for line in decoded.trim_start_matches('\u{feff}').lines() {
        let cleaned = line.replace('\0', "");
        let name = cleaned.trim();
        if !name.is_empty() && seen.insert(name.to_owned()) {
            distros.push(name.to_owned());
        }
    }
    distros
}

fn decode_utf16le(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|chunk| u16::from_le_bytes(*chunk))
        .collect();
    String::from_utf16_lossy(&units)
}

/// Parses `/etc/shells` lines, skipping comments, empty lines, and duplicates.
pub fn parse_etc_shells(content: &str) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut paths = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let path = PathBuf::from(trimmed);
        if seen.insert(path.clone()) {
            paths.push(path);
        }
    }
    paths
}

fn ensure_single_default(shells: &mut [ShellProfile]) {
    if shells.is_empty() {
        return;
    }
    let default_idx = shells.iter().position(|s| s.is_default).unwrap_or(0);
    for (idx, shell) in shells.iter_mut().enumerate() {
        shell.is_default = idx == default_idx;
    }
}

#[cfg(target_os = "windows")]
fn detect_os_shells() -> Vec<ShellProfile> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut shells = Vec::new();

    if let Some(pwsh) = find_pwsh() {
        shells.push(ShellProfile {
            id: "pwsh".into(),
            label: "PowerShell 7".into(),
            kind: ShellKind::PowerShell7,
            program: pwsh,
            args: vec!["-NoLogo".into()],
            is_default: false,
        });
    }

    if let Some(powershell) = find_windows_powershell() {
        shells.push(ShellProfile {
            id: "powershell".into(),
            label: "Windows PowerShell".into(),
            kind: ShellKind::WindowsPowerShell,
            program: powershell,
            args: vec!["-NoLogo".into()],
            is_default: false,
        });
    }

    let cmd_path = find_cmd();
    shells.push(ShellProfile {
        id: "cmd".into(),
        label: "Command Prompt".into(),
        kind: ShellKind::Cmd,
        program: cmd_path,
        args: Vec::new(),
        is_default: false,
    });

    if let Some(git_bash) = find_git_bash() {
        shells.push(ShellProfile {
            id: "git-bash".into(),
            label: "Git Bash".into(),
            kind: ShellKind::GitBash,
            program: git_bash,
            args: vec!["--login".into(), "-i".into()],
            is_default: false,
        });
    }

    if let Some(wsl) = find_wsl()
        && let Ok(output) = Command::new(&wsl)
            .args(["-l", "-q"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        && output.status.success()
    {
        for distro in parse_wsl_distro_list(&output.stdout) {
            shells.push(ShellProfile {
                id: format!("wsl-{}", slugify(&distro)),
                label: format!("WSL: {distro}"),
                kind: ShellKind::WslDistro,
                program: wsl.clone(),
                args: vec!["-d".into(), distro],
                is_default: false,
            });
        }
    }

    shells
}

#[cfg(target_os = "windows")]
fn find_in_path(exe_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(exe_name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn find_pwsh() -> Option<PathBuf> {
    if let Some(found) = find_in_path("pwsh.exe") {
        return Some(found);
    }
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Some(base) = std::env::var_os(var) {
            let candidate = PathBuf::from(base)
                .join("PowerShell")
                .join("7")
                .join("pwsh.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn find_windows_powershell() -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("SystemRoot") {
        let candidate = PathBuf::from(root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    find_in_path("powershell.exe")
}

#[cfg(target_os = "windows")]
fn find_cmd() -> PathBuf {
    if let Some(comspec) = std::env::var_os("ComSpec") {
        let path = PathBuf::from(comspec);
        if path.is_file() {
            return path;
        }
    }
    if let Some(root) = std::env::var_os("SystemRoot") {
        let candidate = PathBuf::from(root).join("System32").join("cmd.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    find_in_path("cmd.exe").unwrap_or_else(|| PathBuf::from("cmd.exe"))
}

#[cfg(target_os = "windows")]
fn find_git_bash() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(var) {
            candidates.push(PathBuf::from(base).join("Git").join("bin").join("bash.exe"));
        }
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local_app_data)
                .join("Programs")
                .join("Git")
                .join("bin")
                .join("bash.exe"),
        );
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(target_os = "windows")]
fn find_wsl() -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("SystemRoot") {
        let candidate = PathBuf::from(root).join("System32").join("wsl.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    find_in_path("wsl.exe")
}

#[cfg(target_os = "windows")]
fn slugify(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn detect_os_shells() -> Vec<ShellProfile> {
    detect_unix_shells("/bin/zsh", "Zsh", ShellKind::Zsh)
}

#[cfg(target_os = "linux")]
fn detect_os_shells() -> Vec<ShellProfile> {
    detect_unix_shells("/bin/sh", "POSIX sh", ShellKind::Other)
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
fn detect_os_shells() -> Vec<ShellProfile> {
    detect_unix_shells("/bin/sh", "POSIX sh", ShellKind::Other)
}

#[cfg(not(target_os = "windows"))]
fn detect_unix_shells(
    fallback_path: &str,
    fallback_label: &str,
    fallback_kind: ShellKind,
) -> Vec<ShellProfile> {
    let mut shells = Vec::new();
    let mut seen_canonical = HashSet::new();

    if let Some(env_shell) = std::env::var_os("SHELL") {
        let path = PathBuf::from(env_shell);
        if path.is_file() {
            let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen_canonical.insert(key) {
                shells.push(unix_profile_from_path(path, true));
            }
        }
    }

    if let Ok(content) = std::fs::read_to_string("/etc/shells") {
        for path in parse_etc_shells(&content) {
            if !path.is_file() {
                continue;
            }
            let key = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen_canonical.insert(key) {
                shells.push(unix_profile_from_path(path, false));
            }
        }
    }

    if shells.is_empty() {
        shells.push(ShellProfile {
            id: fallback_label.to_ascii_lowercase().replace(' ', "-"),
            label: fallback_label.into(),
            kind: fallback_kind,
            program: PathBuf::from(fallback_path),
            args: Vec::new(),
            is_default: true,
        });
    }

    shells
}

#[cfg(not(target_os = "windows"))]
fn unix_profile_from_path(program: PathBuf, is_default: bool) -> ShellProfile {
    let name = program
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("shell");
    let (label, kind) = match name {
        "zsh" => ("Zsh".to_owned(), ShellKind::Zsh),
        "bash" => ("Bash".to_owned(), ShellKind::Bash),
        "fish" => ("Fish".to_owned(), ShellKind::Fish),
        other => (other.to_owned(), ShellKind::Other),
    };
    ShellProfile {
        id: name.to_ascii_lowercase(),
        label,
        kind,
        program,
        args: Vec::new(),
        is_default,
    }
}
