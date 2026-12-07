use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;

use bytes::Bytes;
use parking_lot::Mutex;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use rift_core::{Result, RiftError};
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::shell::ShellProfile;

const READ_CHUNK_SIZE: usize = 32 * 1024;
const OUTPUT_CHANNEL_CAPACITY: usize = 64;
const INPUT_CHANNEL_CAPACITY: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtyDimensions {
    pub cols: u16,
    pub rows: u16,
}

impl PtyDimensions {
    pub const DEFAULT: Self = Self {
        cols: 100,
        rows: 30,
    };

    fn validate(self) -> Result<()> {
        if self.cols == 0 || self.rows == 0 {
            return Err(RiftError::Pty(
                "pty dimensions must be non-zero (cols > 0 and rows > 0)".into(),
            ));
        }
        Ok(())
    }

    fn to_pty_size(self) -> PtySize {
        PtySize {
            rows: self.rows,
            cols: self.cols,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PtySpawnConfig {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub size: PtyDimensions,
}

impl PtySpawnConfig {
    pub fn from_shell(shell: &ShellProfile, size: PtyDimensions) -> Self {
        Self {
            program: shell.program.clone(),
            args: shell.args.clone(),
            cwd: None,
            env: vec![
                ("TERM".into(), "xterm-256color".into()),
                ("COLORTERM".into(), "truecolor".into()),
            ],
            size,
        }
    }
}

struct PtyResources {
    child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
}

impl PtyResources {
    fn teardown(&self) {
        let child = self.child.lock().take();
        let master = self.master.lock().take();

        if let Some(mut child) = child {
            let _ = child.kill();
            drop(master);
            drop(self.writer.lock().take());
            let _ = child.wait();
        } else {
            drop(master);
            drop(self.writer.lock().take());
        }
    }
}

pub struct PtySession {
    resources: Arc<PtyResources>,
    write_tx: mpsc::Sender<Bytes>,
    cancel: CancellationToken,
}

impl PtySession {
    /// Spawns a local PTY child process and wires bounded async read/write loops
    /// bound to `cancel`. Must be called inside a Tokio runtime context.
    pub fn spawn(
        config: PtySpawnConfig,
        cancel: CancellationToken,
    ) -> Result<(Self, mpsc::Receiver<Bytes>)> {
        config.size.validate()?;

        let rt_handle = Handle::try_current()
            .map_err(|_| RiftError::Runtime("PtySession::spawn requires a Tokio runtime".into()))?;

        let pair = native_pty_system()
            .openpty(config.size.to_pty_size())
            .map_err(|e| RiftError::Pty(format!("failed to open PTY: {e}")))?;

        let mut cmd = CommandBuilder::new(&config.program);
        cmd.args(&config.args);
        if let Some(cwd) = &config.cwd {
            cmd.cwd(cwd);
        }
        for (key, value) in &config.env {
            cmd.env(key, value);
        }

        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| RiftError::Pty(format!("failed to spawn PTY child: {e}")))?;
        drop(pair.slave);

        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| RiftError::Pty(format!("failed to clone PTY reader: {e}")))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| RiftError::Pty(format!("failed to take PTY writer: {e}")))?;

        let resources = Arc::new(PtyResources {
            child: Mutex::new(Some(child)),
            writer: Mutex::new(Some(writer)),
            master: Mutex::new(Some(pair.master)),
        });

        let (output_tx, output_rx) = mpsc::channel::<Bytes>(OUTPUT_CHANNEL_CAPACITY);
        let (write_tx, write_rx) = mpsc::channel::<Bytes>(INPUT_CHANNEL_CAPACITY);

        spawn_reader_task(reader, output_tx, cancel.clone(), rt_handle);
        spawn_writer_task(write_rx, Arc::clone(&resources), cancel.clone());
        spawn_cleanup_task(Arc::clone(&resources), cancel.clone());

        Ok((
            Self {
                resources,
                write_tx,
                cancel,
            },
            output_rx,
        ))
    }

    pub async fn write(&self, data: impl Into<Bytes>) -> Result<()> {
        if self.cancel.is_cancelled() {
            return Err(RiftError::Pty("pty session is closed".into()));
        }
        self.write_tx
            .send(data.into())
            .await
            .map_err(|_| RiftError::Pty("pty writer channel closed".into()))
    }

    /// Non-blocking write for synchronous callbacks such as terminal DSR replies (`Event::PtyWrite`).
    pub fn try_write(&self, data: impl Into<Bytes>) -> Result<()> {
        if self.cancel.is_cancelled() {
            return Err(RiftError::Pty("pty session is closed".into()));
        }
        self.write_tx
            .try_send(data.into())
            .map_err(|e| RiftError::Pty(format!("failed to enqueue PTY write: {e}")))
    }

    pub fn resize(&self, size: PtyDimensions) -> Result<()> {
        size.validate()?;
        if self.cancel.is_cancelled() {
            return Err(RiftError::Pty("pty session is closed".into()));
        }
        let guard = self.resources.master.lock();
        let Some(ref master) = *guard else {
            return Err(RiftError::Pty("pty session is closed".into()));
        };
        master
            .resize(size.to_pty_size())
            .map_err(|e| RiftError::Pty(format!("failed to resize PTY: {e}")))
    }

    pub fn cancel_token(&self) -> CancellationToken {
        self.cancel.clone()
    }

    pub fn close(&self) {
        self.cancel.cancel();
        self.resources.teardown();
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        self.close();
    }
}

fn spawn_reader_task(
    mut reader: Box<dyn Read + Send>,
    output_tx: mpsc::Sender<Bytes>,
    cancel: CancellationToken,
    rt_handle: Handle,
) {
    drop(tokio::task::spawn_blocking(move || {
        let mut buf = vec![0_u8; READ_CHUNK_SIZE];
        loop {
            if cancel.is_cancelled() {
                break;
            }
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if cancel.is_cancelled() {
                        break;
                    }
                    let chunk = Bytes::copy_from_slice(&buf[..n]);
                    let sent = rt_handle.block_on(async {
                        matches!(
                            cancel.run_until_cancelled(output_tx.send(chunk)).await,
                            Some(Ok(()))
                        )
                    });
                    if !sent {
                        break;
                    }
                }
                Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        cancel.cancel();
    }));
}

fn spawn_writer_task(
    mut write_rx: mpsc::Receiver<Bytes>,
    resources: Arc<PtyResources>,
    cancel: CancellationToken,
) {
    drop(tokio::spawn(async move {
        while let Some(Some(chunk)) = cancel.run_until_cancelled(write_rx.recv()).await {
            let res_ref = Arc::clone(&resources);
            let res = tokio::task::spawn_blocking(move || {
                let mut guard = res_ref.writer.lock();
                if let Some(ref mut sink) = *guard {
                    sink.write_all(&chunk)?;
                    sink.flush()?;
                }
                std::io::Result::Ok(())
            })
            .await;
            if !matches!(res, Ok(Ok(()))) {
                break;
            }
        }
        drop(resources.writer.lock().take());
    }));
}

fn spawn_cleanup_task(resources: Arc<PtyResources>, cancel: CancellationToken) {
    drop(tokio::spawn(async move {
        cancel.cancelled().await;
        drop(tokio::task::spawn_blocking(move || resources.teardown()).await);
    }));
}
