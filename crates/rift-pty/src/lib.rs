pub mod session;
pub mod shell;

pub use rift_core::{Result, RiftError};
pub use session::{PtyDimensions, PtySession, PtySpawnConfig};
pub use shell::{
    NativeShellDetector, ShellDetector, ShellKind, ShellProfile, default_shell, detect_shells,
    parse_etc_shells, parse_wsl_distro_list,
};

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use tokio_util::sync::CancellationToken;

    use super::*;

    #[test]
    fn parse_wsl_distro_list_handles_utf16le_with_and_without_bom() {
        let mut with_bom = vec![0xFF_u8, 0xFE];
        for unit in "Ubuntu-24.04\r\nDebian\r\n\r\n".encode_utf16() {
            with_bom.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(
            parse_wsl_distro_list(&with_bom),
            vec!["Ubuntu-24.04".to_string(), "Debian".to_string()]
        );

        let mut without_bom = Vec::new();
        for unit in "Arch\r\n  Alpine  \r\n".encode_utf16() {
            without_bom.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(
            parse_wsl_distro_list(&without_bom),
            vec!["Arch".to_string(), "Alpine".to_string()]
        );
    }

    #[test]
    fn parse_wsl_distro_list_handles_utf8_and_strips_blank_lines() {
        let raw = b"Ubuntu\n\n  kali-linux  \r\n";
        assert_eq!(
            parse_wsl_distro_list(raw),
            vec!["Ubuntu".to_string(), "kali-linux".to_string()]
        );
        assert!(parse_wsl_distro_list(b"").is_empty());
    }

    #[test]
    fn parse_etc_shells_ignores_comments_blanks_and_duplicates() {
        let content = "\
# /etc/shells: valid login shells
/bin/sh
/bin/bash

/usr/bin/zsh
/bin/bash
  /usr/local/bin/fish  
# trailing comment
";
        assert_eq!(
            parse_etc_shells(content),
            vec![
                PathBuf::from("/bin/sh"),
                PathBuf::from("/bin/bash"),
                PathBuf::from("/usr/bin/zsh"),
                PathBuf::from("/usr/local/bin/fish"),
            ]
        );
    }

    #[test]
    fn native_shell_detector_returns_at_least_one_default_shell() {
        let shells = detect_shells();
        assert!(!shells.is_empty(), "expected at least one OS shell");
        let defaults = shells.iter().filter(|s| s.is_default).count();
        assert_eq!(defaults, 1, "expected exactly one default shell");
        assert!(default_shell().is_some());
    }

    #[tokio::test]
    async fn spawn_rejects_zero_dimensions() {
        let shell = ShellProfile {
            id: "test".into(),
            label: "Test".into(),
            kind: ShellKind::Other,
            program: PathBuf::from("sh"),
            args: Vec::new(),
            is_default: true,
        };
        let cfg = PtySpawnConfig::from_shell(&shell, PtyDimensions { cols: 0, rows: 24 });
        assert!(matches!(
            PtySession::spawn(cfg, CancellationToken::new()),
            Err(RiftError::Pty(msg)) if msg.contains("dimension")
        ));
    }

    #[tokio::test]
    async fn pty_write_read_resize_and_cancellation_work_end_to_end() {
        #[cfg(target_os = "windows")]
        let (program, args, cmd_line) = (
            PathBuf::from("cmd.exe"),
            vec!["/Q".to_string()],
            b"echo RIFT_PTY_ROUNDTRIP_OK\r\n".as_slice(),
        );
        #[cfg(not(target_os = "windows"))]
        let (program, args, cmd_line) = (
            PathBuf::from("/bin/sh"),
            Vec::new(),
            b"echo RIFT_PTY_ROUNDTRIP_OK\n".as_slice(),
        );

        let cfg = PtySpawnConfig {
            program,
            args,
            cwd: None,
            env: vec![("TERM".into(), "xterm-256color".into())],
            size: PtyDimensions { cols: 80, rows: 24 },
        };
        let cancel = CancellationToken::new();
        let (session, mut rx) = PtySession::spawn(cfg, cancel.clone()).unwrap();

        // Resize must succeed on live PTY.
        session
            .resize(PtyDimensions {
                cols: 120,
                rows: 40,
            })
            .unwrap();

        // Write command and wait for echoed output marker.
        session.write(cmd_line.to_vec()).await.unwrap();

        let mut captured = Vec::new();
        let mut dsr_replied = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout(Duration::from_millis(250), rx.recv()).await {
                Ok(Some(chunk)) => {
                    captured.extend_from_slice(&chunk);
                    // Windows ConPTY sends a DSR cursor query (`ESC[6n`) on startup and waits
                    // for the terminal emulator's CPR reply before streaming shell output.
                    if !dsr_replied && String::from_utf8_lossy(&captured).contains("\x1b[6n") {
                        dsr_replied = true;
                        session.try_write(&b"\x1b[1;1R"[..]).unwrap();
                    }
                    if String::from_utf8_lossy(&captured).contains("RIFT_PTY_ROUNDTRIP_OK") {
                        break;
                    }
                }
                Ok(None) => break,
                Err(_) => {}
            }
        }
        assert!(
            String::from_utf8_lossy(&captured).contains("RIFT_PTY_ROUNDTRIP_OK"),
            "did not observe marker in PTY output: {:?}",
            String::from_utf8_lossy(&captured)
        );

        // Cancelling the token must close the session and terminate reader cleanly.
        cancel.cancel();
        let closed = tokio::time::timeout(Duration::from_secs(5), async {
            while rx.recv().await.is_some() {}
        })
        .await;
        assert!(
            closed.is_ok(),
            "PTY output stream did not close cleanly after cancellation"
        );
    }

    #[tokio::test]
    async fn dropping_session_cancels_and_closes_output_stream() {
        #[cfg(target_os = "windows")]
        let (program, args) = (PathBuf::from("cmd.exe"), vec!["/Q".to_string()]);
        #[cfg(not(target_os = "windows"))]
        let (program, args) = (PathBuf::from("/bin/sh"), Vec::new());

        let cfg = PtySpawnConfig {
            program,
            args,
            cwd: None,
            env: vec![("TERM".into(), "xterm-256color".into())],
            size: PtyDimensions::DEFAULT,
        };
        let cancel = CancellationToken::new();
        let (session, mut rx) = PtySession::spawn(cfg, cancel.clone()).unwrap();
        assert!(matches!(
            session.resize(PtyDimensions { cols: 80, rows: 0 }),
            Err(RiftError::Pty(msg)) if msg.contains("dimension")
        ));

        drop(session);
        assert!(cancel.is_cancelled());
        let closed = tokio::time::timeout(Duration::from_secs(5), async {
            while rx.recv().await.is_some() {}
        })
        .await;
        assert!(
            closed.is_ok(),
            "PTY output stream did not close cleanly after Drop"
        );
    }
}
