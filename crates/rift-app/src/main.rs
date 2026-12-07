#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod power;
mod theme;
mod views;
mod widgets;

use std::future::Future;
use std::num::NonZeroUsize;
use std::process::ExitCode;

use iced::{Size, window};
use mimalloc::MiMalloc;
use rift_core::{Result, RiftError};
use tracing_subscriber::EnvFilter;

use crate::app::RiftApp;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

const MAX_TOKIO_WORKERS: usize = 4;
const FALLBACK_TOKIO_WORKERS: usize = 2;

fn bounded_worker_threads(available: Option<NonZeroUsize>) -> usize {
    available
        .map(|n| n.get().min(MAX_TOKIO_WORKERS))
        .unwrap_or(FALLBACK_TOKIO_WORKERS)
}

fn build_runtime() -> std::io::Result<tokio::runtime::Runtime> {
    let workers = bounded_worker_threads(std::thread::available_parallelism().ok());
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .thread_name("rift-worker")
        .enable_all()
        .build()
}

/// Single bounded Tokio runtime (max 4 workers) shared between `iced` and all background tasks.
struct BoundedTokioExecutor(tokio::runtime::Runtime);

impl iced::Executor for BoundedTokioExecutor {
    fn new() -> std::result::Result<Self, iced::futures::io::Error> {
        Ok(Self(build_runtime()?))
    }

    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        drop(self.0.spawn(future));
    }

    fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = self.0.enter();
        f()
    }

    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.0.block_on(future)
    }
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

fn run() -> Result<()> {
    init_tracing();
    iced::application(RiftApp::boot, RiftApp::update, RiftApp::view)
        .title(RiftApp::title)
        .theme(RiftApp::theme)
        .subscription(RiftApp::subscription)
        .window(window::Settings {
            size: Size::new(1040.0, 660.0),
            min_size: Some(Size::new(620.0, 440.0)),
            exit_on_close_request: false,
            ..window::Settings::default()
        })
        .executor::<BoundedTokioExecutor>()
        .run()
        .map_err(|err| RiftError::Runtime(err.to_string()))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!(error = %err, "fatal startup error");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_threads_are_capped_at_four() {
        assert_eq!(bounded_worker_threads(NonZeroUsize::new(1)), 1);
        assert_eq!(bounded_worker_threads(NonZeroUsize::new(2)), 2);
        assert_eq!(bounded_worker_threads(NonZeroUsize::new(4)), 4);
        assert_eq!(bounded_worker_threads(NonZeroUsize::new(16)), 4);
        assert_eq!(bounded_worker_threads(None), FALLBACK_TOKIO_WORKERS);
    }

    #[test]
    fn bounded_runtime_builds_and_executes() {
        let rt = build_runtime().unwrap();
        let value = rt.block_on(async { 42_u8 });
        assert_eq!(value, 42);
    }
}
