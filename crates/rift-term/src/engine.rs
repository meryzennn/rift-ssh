use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event as TermEvent, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::search::{RegexIter, RegexSearch};
use alacritty_terminal::term::{self, Term, TermMode};
use alacritty_terminal::vte::ansi;
use bytes::Bytes;
use parking_lot::Mutex;
use rift_core::{Result, RiftError};
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;

pub const DEFAULT_SCROLLBACK_LINES: usize = 5_000;
pub const DEFAULT_COALESCE_INTERVAL: Duration = Duration::from_millis(16);
const MAX_SEARCH_MATCHES: usize = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermDimensions {
    pub cols: usize,
    pub rows: usize,
}

impl TermDimensions {
    fn validate(self) -> Result<()> {
        if self.cols == 0 || self.rows == 0 {
            return Err(RiftError::Term(
                "terminal dimensions must be non-zero (cols > 0 and rows > 0)".into(),
            ));
        }
        Ok(())
    }
}

impl Dimensions for TermDimensions {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchMatch {
    pub start: Point,
    pub end: Point,
}

impl SearchMatch {
    pub fn contains(&self, point: Point) -> bool {
        point >= self.start && point <= self.end
    }
}

type PtyWriteCallback = Arc<dyn Fn(String) + Send + Sync>;

#[derive(Clone)]
pub struct TermEventProxy {
    on_pty_write: PtyWriteCallback,
    dirty: Arc<AtomicBool>,
    notify: Arc<Notify>,
    title: Arc<Mutex<Option<String>>>,
}

impl TermEventProxy {
    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
        self.notify.notify_one();
    }
}

impl EventListener for TermEventProxy {
    fn send_event(&self, event: TermEvent) {
        match event {
            TermEvent::PtyWrite(text) => (self.on_pty_write)(text),
            TermEvent::Title(title) => {
                *self.title.lock() = Some(title);
                self.mark_dirty();
            }
            TermEvent::ResetTitle => {
                *self.title.lock() = None;
                self.mark_dirty();
            }
            TermEvent::Wakeup => self.mark_dirty(),
            _ => {}
        }
    }
}

struct TerminalInner {
    term: Mutex<Term<TermEventProxy>>,
    parser: Mutex<ansi::Processor>,
    dirty: Arc<AtomicBool>,
    notify: Arc<Notify>,
    title: Arc<Mutex<Option<String>>>,
    bytes_processed: AtomicU64,
}

impl TerminalInner {
    fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
        self.notify.notify_one();
    }
}

/// Thread-safe terminal emulator wrapper with bounded scrollback and 16ms frame coalescing.
#[derive(Clone)]
pub struct TerminalEngine {
    inner: Arc<TerminalInner>,
}

impl TerminalEngine {
    pub fn new(
        cols: usize,
        rows: usize,
        scrollback_lines: usize,
        on_pty_write: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Self> {
        let dims = TermDimensions { cols, rows };
        dims.validate()?;

        let dirty = Arc::new(AtomicBool::new(false));
        let notify = Arc::new(Notify::new());
        let title = Arc::new(Mutex::new(None));

        let proxy = TermEventProxy {
            on_pty_write: Arc::new(on_pty_write),
            dirty: Arc::clone(&dirty),
            notify: Arc::clone(&notify),
            title: Arc::clone(&title),
        };

        let config = term::Config {
            scrolling_history: scrollback_lines,
            ..term::Config::default()
        };
        let term = Term::new(config, &dims, proxy);

        Ok(Self {
            inner: Arc::new(TerminalInner {
                term: Mutex::new(term),
                parser: Mutex::new(ansi::Processor::new()),
                dirty,
                notify,
                title,
                bytes_processed: AtomicU64::new(0),
            }),
        })
    }

    pub fn feed_bytes(&self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        {
            let mut parser = self.inner.parser.lock();
            let mut term = self.inner.term.lock();
            parser.advance(&mut *term, bytes);
        }
        self.inner
            .bytes_processed
            .fetch_add(bytes.len() as u64, Ordering::Relaxed);
        self.inner.mark_dirty();
    }

    /// Spawns a background worker draining incoming PTY/SSH bytes into `Term`
    /// until the stream closes or `cancel` is triggered.
    pub fn attach_byte_stream(
        &self,
        mut rx: mpsc::Receiver<Bytes>,
        cancel: CancellationToken,
    ) -> tokio::task::JoinHandle<()> {
        let engine = self.clone();
        tokio::spawn(async move {
            while let Some(Some(chunk)) = cancel.run_until_cancelled(rx.recv()).await {
                engine.feed_bytes(&chunk);
            }
        })
    }

    /// Leading-edge + trailing-edge frame coalescer:
    /// - Emits 0 ticks at rest (completely parked on `Notify`, 0.0% idle CPU).
    /// - Emits immediately (<1ms) on an idle keystroke/packet.
    /// - Caps sustained output bursts to at most 1 redraw per `interval` (16ms ≈ 60Hz).
    pub fn spawn_coalescer(
        &self,
        interval: Duration,
        cancel: CancellationToken,
    ) -> mpsc::Receiver<()> {
        let (tx, rx) = mpsc::channel(1);
        let dirty = Arc::clone(&self.inner.dirty);
        let notify = Arc::clone(&self.inner.notify);

        drop(tokio::spawn(async move {
            let mut last_emit: Option<Instant> = None;

            loop {
                if !dirty.load(Ordering::Acquire)
                    && cancel
                        .run_until_cancelled(notify.notified())
                        .await
                        .is_none()
                {
                    break;
                }

                if let Some(prev) = last_emit {
                    let elapsed = prev.elapsed();
                    if elapsed < interval
                        && cancel
                            .run_until_cancelled(tokio::time::sleep(interval - elapsed))
                            .await
                            .is_none()
                    {
                        break;
                    }
                }

                if dirty.swap(false, Ordering::AcqRel) {
                    last_emit = Some(Instant::now());
                    if tx.try_send(()).is_err() && tx.is_closed() {
                        break;
                    }
                }
            }
        }));

        rx
    }

    pub fn resize(&self, cols: usize, rows: usize) -> Result<()> {
        let dims = TermDimensions { cols, rows };
        dims.validate()?;
        {
            let mut term = self.inner.term.lock();
            if term.columns() == cols && term.screen_lines() == rows {
                return Ok(());
            }
            term.resize(dims);
        }
        self.inner.mark_dirty();
        Ok(())
    }

    pub fn scroll(&self, delta: i32) {
        if delta == 0 {
            return;
        }
        self.inner.term.lock().scroll_display(Scroll::Delta(delta));
        self.inner.mark_dirty();
    }

    pub fn scroll_to_bottom(&self) {
        let mut term = self.inner.term.lock();
        if term.grid().display_offset() != 0 {
            term.scroll_display(Scroll::Bottom);
            drop(term);
            self.inner.mark_dirty();
        }
    }

    pub fn scroll_to_line(&self, line: Line) {
        let mut term = self.inner.term.lock();
        let screen_lines = term.screen_lines() as i32;
        let history_size = term.history_size() as i32;
        let current_offset = term.grid().display_offset() as i32;

        let desired_offset = (screen_lines / 2 - line.0).clamp(0, history_size);
        let delta = desired_offset - current_offset;
        if delta != 0 {
            term.scroll_display(Scroll::Delta(delta));
            drop(term);
            self.inner.mark_dirty();
        }
    }

    pub fn viewport_to_point(&self, col: usize, row: usize) -> Point {
        let term = self.inner.term.lock();
        let max_col = term.columns().saturating_sub(1);
        let max_row = term.screen_lines().saturating_sub(1);
        let clamped_col = col.min(max_col);
        let clamped_row = row.min(max_row);
        let display_offset = term.grid().display_offset() as i32;
        Point::new(
            Line(clamped_row as i32 - display_offset),
            Column(clamped_col),
        )
    }

    pub fn start_selection(&self, point: Point, side: Side, ty: SelectionType) {
        self.inner.term.lock().selection = Some(Selection::new(ty, point, side));
        self.inner.mark_dirty();
    }

    pub fn update_selection(&self, point: Point, side: Side) {
        let mut term = self.inner.term.lock();
        if let Some(selection) = term.selection.as_mut() {
            selection.update(point, side);
            drop(term);
            self.inner.mark_dirty();
        }
    }

    pub fn clear_selection(&self) {
        let mut term = self.inner.term.lock();
        if term.selection.take().is_some() {
            drop(term);
            self.inner.mark_dirty();
        }
    }

    pub fn selection_to_string(&self) -> Option<String> {
        self.inner.term.lock().selection_to_string()
    }

    pub fn search_scrollback(
        &self,
        query: &str,
        case_sensitive: bool,
        use_regex: bool,
    ) -> Result<Vec<SearchMatch>> {
        if query.is_empty() {
            return Ok(Vec::new());
        }

        let body = if use_regex {
            query.to_owned()
        } else {
            escape_regex_literal(query)
        };
        let pattern = if case_sensitive {
            format!("(?-i){body}")
        } else {
            format!("(?i){body}")
        };

        let mut regex = RegexSearch::new(&pattern)
            .map_err(|e| RiftError::Term(format!("invalid search pattern: {e}")))?;

        let term = self.inner.term.lock();
        let start = Point::new(term.topmost_line(), Column(0));
        let end = Point::new(term.bottommost_line(), term.last_column());

        let matches = RegexIter::new(start, end, Direction::Right, &term, &mut regex)
            .take(MAX_SEARCH_MATCHES)
            .map(|m| SearchMatch {
                start: *m.start(),
                end: *m.end(),
            })
            .collect();

        Ok(matches)
    }

    pub fn mode(&self) -> TermMode {
        *self.inner.term.lock().mode()
    }

    pub fn title(&self) -> Option<String> {
        self.inner.title.lock().clone()
    }

    pub fn history_size(&self) -> usize {
        self.inner.term.lock().history_size()
    }

    pub fn bytes_processed(&self) -> u64 {
        self.inner.bytes_processed.load(Ordering::Relaxed)
    }

    pub fn with_term<R>(&self, f: impl FnOnce(&Term<TermEventProxy>) -> R) -> R {
        let term = self.inner.term.lock();
        f(&term)
    }

    pub fn mark_dirty(&self) {
        self.inner.mark_dirty();
    }
}

fn escape_regex_literal(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len() + 8);
    for ch in input.chars() {
        if matches!(
            ch,
            '\\' | '.' | '+' | '*' | '?' | '(' | ')' | '|' | '[' | ']' | '{' | '}' | '^' | '$'
        ) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}
