pub mod color;
pub mod engine;
pub mod input;

pub use alacritty_terminal::index::{Column, Line, Point, Side};
pub use alacritty_terminal::selection::SelectionType;
pub use alacritty_terminal::term::{TermMode, cell};
pub use alacritty_terminal::vte::ansi;
pub use color::{Rgb, TerminalPalette};
pub use engine::{
    DEFAULT_COALESCE_INTERVAL, DEFAULT_SCROLLBACK_LINES, SearchMatch, TermDimensions,
    TermEventProxy, TerminalEngine,
};
pub use input::{KeyModifiers, TerminalKey, encode_key, encode_paste};
pub use rift_core::{Result, RiftError};

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use parking_lot::Mutex;
    use tokio::sync::mpsc;
    use tokio_util::sync::CancellationToken;

    use super::*;

    #[test]
    fn bounded_scrollback_caps_history_at_configured_limit() {
        assert_eq!(DEFAULT_SCROLLBACK_LINES, 5_000);
        assert_eq!(DEFAULT_COALESCE_INTERVAL, Duration::from_millis(16));

        let engine = TerminalEngine::new(80, 10, 25, |_| {}).unwrap();
        for i in 0..120 {
            engine.feed_bytes(format!("line-{i:03}\r\n").as_bytes());
        }
        assert!(engine.history_size() <= 25);
        assert_eq!(engine.history_size(), 25);
        assert!(engine.bytes_processed() > 0);
    }

    #[test]
    fn pty_write_event_forwards_dsr_cursor_report_immediately() {
        let replies: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&replies);
        let engine = TerminalEngine::new(80, 24, 100, move |text| {
            sink.lock().push(text);
        })
        .unwrap();

        engine.feed_bytes(b"\x1b[6n");
        let captured = replies.lock().clone();
        assert_eq!(captured, vec!["\x1b[1;1R".to_string()]);
    }

    #[tokio::test]
    async fn coalescer_emits_zero_redraws_at_rest_and_coalesces_flood() {
        let engine = TerminalEngine::new(80, 24, 100, |_| {}).unwrap();
        let cancel = CancellationToken::new();
        let mut redraw_rx = engine.spawn_coalescer(Duration::from_millis(16), cancel.clone());

        // Drain any initial redraw if present, then assert 0 redraws during 80ms of rest.
        let _ = tokio::time::timeout(Duration::from_millis(25), redraw_rx.recv()).await;
        let idle_tick = tokio::time::timeout(Duration::from_millis(80), redraw_rx.recv()).await;
        assert!(idle_tick.is_err(), "expected zero redraws at rest");

        // Feed a rapid burst of 200 chunks over ~40ms via async stream worker.
        let (byte_tx, byte_rx) = mpsc::channel(256);
        let worker = engine.attach_byte_stream(byte_rx, cancel.clone());

        let burst_start = Instant::now();
        for i in 0..200_u32 {
            byte_tx
                .send(bytes::Bytes::from(format!("burst line {i}\r\n")))
                .await
                .unwrap();
            if i % 50 == 49 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        drop(byte_tx);
        worker.await.unwrap();

        let mut redraws = 0_usize;
        while tokio::time::timeout(Duration::from_millis(35), redraw_rx.recv())
            .await
            .ok()
            .flatten()
            .is_some()
        {
            redraws += 1;
        }
        let elapsed_ms = burst_start.elapsed().as_millis();
        assert!(
            (1..=10).contains(&redraws),
            "expected coalesced redraws (1..=10) for 200 chunks over {elapsed_ms}ms, got {redraws}"
        );

        cancel.cancel();
    }

    #[tokio::test]
    async fn coalescer_delivers_idle_keystroke_redraw_under_ten_milliseconds() {
        let engine = TerminalEngine::new(80, 24, 100, |_| {}).unwrap();
        let cancel = CancellationToken::new();
        let mut redraw_rx = engine.spawn_coalescer(Duration::from_millis(16), cancel.clone());

        // Wait until coalescer is parked past one frame interval.
        tokio::time::sleep(Duration::from_millis(25)).await;

        let t0 = Instant::now();
        engine.feed_bytes(b"a");
        let tick = tokio::time::timeout(Duration::from_millis(50), redraw_rx.recv()).await;
        assert!(matches!(tick, Ok(Some(()))));
        assert!(
            t0.elapsed() < Duration::from_millis(10),
            "expected leading-edge redraw < 10ms, took {:?}",
            t0.elapsed()
        );

        cancel.cancel();
    }

    #[tokio::test]
    async fn heavy_output_flood_respects_scrollback_cap_and_60hz_redraw_ceiling() {
        let engine = TerminalEngine::new(100, 30, DEFAULT_SCROLLBACK_LINES, |_| {}).unwrap();
        let cancel = CancellationToken::new();
        let mut redraw_rx = engine.spawn_coalescer(DEFAULT_COALESCE_INTERVAL, cancel.clone());
        let (byte_tx, byte_rx) = mpsc::channel(64);
        let worker = engine.attach_byte_stream(byte_rx, cancel.clone());

        // Stream ~8,000 lines (~640 KB) in 32 chunks over ~100ms.
        let mut chunk_buf = String::with_capacity(20_000);
        for line_idx in 0..250_u32 {
            chunk_buf.push_str(&format!(
                "RIFTSSH_FLOOD_0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ {line_idx:04}\r\n"
            ));
        }
        let payload = bytes::Bytes::from(chunk_buf);

        let producer = tokio::spawn(async move {
            for i in 0..32_u32 {
                if byte_tx.send(payload.clone()).await.is_err() {
                    break;
                }
                if i % 4 == 3 {
                    tokio::time::sleep(Duration::from_millis(12)).await;
                }
            }
        });

        let mut redraws = 0_usize;
        let start = Instant::now();
        loop {
            match tokio::time::timeout(Duration::from_millis(40), redraw_rx.recv()).await {
                Ok(Some(())) => redraws += 1,
                Ok(None) => break,
                Err(_) if producer.is_finished() => break,
                Err(_) => {}
            }
        }
        producer.await.unwrap();
        worker.await.unwrap();

        let elapsed_ms = start.elapsed().as_millis() as usize;
        let max_expected_redraws = (elapsed_ms / 16) + 3;
        assert!(
            redraws >= 1 && redraws <= max_expected_redraws,
            "expected 1..={max_expected_redraws} coalesced redraws over {elapsed_ms}ms, got {redraws}"
        );
        assert_eq!(engine.history_size(), DEFAULT_SCROLLBACK_LINES);

        // Once settled, coalescer must emit zero redraws.
        let idle = tokio::time::timeout(Duration::from_millis(70), redraw_rx.recv()).await;
        assert!(idle.is_err(), "expected zero redraws after flood settled");

        cancel.cancel();
    }

    #[test]
    fn scrollback_search_finds_literal_and_regex_matches_across_history() {
        let engine = TerminalEngine::new(80, 5, 100, |_| {}).unwrap();
        engine.feed_bytes(b"alpha err-101 [0]\r\n");
        for i in 0..8 {
            engine.feed_bytes(format!("filler line {i}\r\n").as_bytes());
        }
        engine.feed_bytes(b"BETA ERR-202 [0]\r\n");

        // Case-insensitive literal search (special regex chars `[0]` escaped automatically).
        let literal_matches = engine.search_scrollback("[0]", false, false).unwrap();
        assert_eq!(literal_matches.len(), 2);

        // Case-sensitive vs case-insensitive search.
        let ci = engine.search_scrollback("err-", false, false).unwrap();
        let cs = engine.search_scrollback("err-", true, false).unwrap();
        assert_eq!(ci.len(), 2);
        assert_eq!(cs.len(), 1);

        // Regex search across scrollback history + active viewport.
        let regex_matches = engine.search_scrollback(r"err-\d{3}", false, true).unwrap();
        assert_eq!(regex_matches.len(), 2);

        // Scrolling to historical match moves display_offset > 0.
        engine.scroll_to_line(regex_matches[0].start.line);
        let offset = engine.with_term(|term| term.grid().display_offset());
        assert!(offset > 0, "expected viewport to scroll into history");
    }

    #[test]
    fn selection_extracts_selected_text_and_clears_cleanly() {
        let engine = TerminalEngine::new(80, 10, 100, |_| {}).unwrap();
        engine.feed_bytes(b"hello riftssh world");

        let start = engine.viewport_to_point(6, 0);
        let end = engine.viewport_to_point(12, 0);
        engine.start_selection(start, Side::Left, SelectionType::Simple);
        engine.update_selection(end, Side::Right);

        assert_eq!(engine.selection_to_string().as_deref(), Some("riftssh"));
        engine.clear_selection();
        assert_eq!(engine.selection_to_string(), None);
    }

    #[test]
    fn keyboard_encoder_handles_app_cursor_ctrl_keys_and_bracketed_paste() {
        let none = KeyModifiers::default();
        let ctrl = KeyModifiers { ctrl: true, ..none };
        let shift = KeyModifiers {
            shift: true,
            ..none
        };

        assert_eq!(
            encode_key(&TerminalKey::Char("c".into()), ctrl, TermMode::empty()),
            Some(vec![0x03])
        );
        assert_eq!(
            encode_key(&TerminalKey::Char("u".into()), ctrl, TermMode::empty()),
            Some(vec![0x15])
        );
        assert_eq!(
            encode_key(&TerminalKey::ArrowUp, none, TermMode::empty()),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_key(&TerminalKey::ArrowUp, none, TermMode::APP_CURSOR),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(
            encode_key(&TerminalKey::ArrowRight, ctrl, TermMode::empty()),
            Some(b"\x1b[1;5C".to_vec())
        );
        assert_eq!(
            encode_key(&TerminalKey::Tab, shift, TermMode::empty()),
            Some(b"\x1b[Z".to_vec())
        );

        // Bracketed paste wraps payload and strips nested end markers.
        let pasted = encode_paste("ls\x1b[201~; rm -rf", TermMode::BRACKETED_PASTE);
        assert_eq!(pasted, b"\x1b[200~ls; rm -rf\x1b[201~");
        let plain = encode_paste("echo hi\r\necho bye", TermMode::empty());
        assert_eq!(plain, b"echo hi\recho bye");
    }

    #[test]
    fn palette_resolves_truecolor_256_cube_grayscale_and_named_colors() {
        let palette = TerminalPalette::rift_dark();
        assert_eq!(
            palette.resolve(
                ansi::Color::Spec(ansi::Rgb {
                    r: 12,
                    g: 34,
                    b: 56
                }),
                true
            ),
            Rgb::new(12, 34, 56)
        );
        assert_eq!(
            palette.resolve(ansi::Color::Named(ansi::NamedColor::Background), false),
            palette.background
        );
        assert_eq!(
            palette.resolve(ansi::Color::Indexed(196), true),
            Rgb::new(255, 0, 0)
        );
        assert_eq!(
            palette.resolve(ansi::Color::Indexed(232), true),
            Rgb::new(8, 8, 8)
        );
        assert_eq!(
            palette.resolve(ansi::Color::Indexed(255), true),
            Rgb::new(238, 238, 238)
        );
    }
}
