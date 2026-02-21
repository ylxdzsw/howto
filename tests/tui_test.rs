mod common;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use common::mock_server::{get_mock_server_url, test_connection};
use common::test_harness::TestHarness;
use portable_pty::{CommandBuilder, PtySize, native_pty_system};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn howto_path() -> PathBuf {
    std::env::var("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            std::env::current_exe()
                .unwrap()
                .parent()
                .unwrap()
                .parent()
                .unwrap()
                .to_path_buf()
        })
        .join("target/debug/howto")
}

fn create_test_env() -> (PathBuf, PathBuf) {
    let id = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
    let base = std::env::temp_dir().join(format!("howto_test_{}", id));
    let config_dir = base.join("config");
    let cache_dir = base.join("cache");
    std::fs::create_dir_all(&config_dir).ok();
    std::fs::create_dir_all(&cache_dir).ok();

    let config_path = config_dir.join("howto").join("config.json");
    std::fs::create_dir_all(config_path.parent().unwrap()).ok();
    std::fs::write(
        &config_path,
        format!(
            r#"{{"api_key":"test","model":"test/model","api_url":"{}"}}"#,
            get_mock_server_url()
        ),
    )
    .ok();

    (config_dir, cache_dir)
}

fn build_cmd(query: &str, config_dir: &Path, cache_dir: &Path) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg(query);
    cmd.env("XDG_CONFIG_HOME", config_dir.to_str().unwrap());
    cmd.env("XDG_CACHE_HOME", cache_dir.to_str().unwrap());
    cmd.env("RUST_BACKTRACE", "0");
    cmd
}

fn spawn_tui(query: &str, config_dir: &Path, cache_dir: &Path) -> (Box<dyn Read>, Box<dyn Write>) {
    let pty = native_pty_system();
    let pair = pty
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let _child = pair
        .slave
        .spawn_command(build_cmd(query, config_dir, cache_dir))
        .unwrap();
    drop(pair.slave);
    (
        pair.master.try_clone_reader().unwrap(),
        pair.master.take_writer().unwrap(),
    )
}

fn read_until(reader: &mut dyn Read, marker: &str, timeout_ms: u64) -> String {
    let mut output = String::new();
    let start = std::time::Instant::now();
    let mut buf = [0u8; 8192];

    while (start.elapsed().as_millis() as u64) < timeout_ms {
        std::thread::sleep(Duration::from_millis(50));
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                output.push_str(&String::from_utf8_lossy(&buf[..n]));
                if marker.is_empty() || output.contains(marker) {
                    break;
                }
            }
            Err(_) => continue,
        }
    }
    output
}

fn strip_ansi(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.peek() == Some(&'[') {
            chars.next();
            while let Some(&ch) = chars.peek() {
                chars.next();
                if ch.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            r.push(c);
        }
    }
    r
}

// ==================== BASIC TESTS ====================

#[test]
fn test_mock_server() {
    assert!(test_connection());
}

#[test]
fn test_pty_echo() {
    let pty = native_pty_system();
    let pair = pty
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .unwrap();
    let mut cmd = CommandBuilder::new("echo");
    cmd.arg("hello");
    let _child = pair.slave.spawn_command(cmd).unwrap();
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader().unwrap();
    let mut buf = [0u8; 1024];
    let n = reader.read(&mut buf).unwrap();
    assert!(String::from_utf8_lossy(&buf[..n]).contains("hello"));
}

// ==================== API & RENDERING ====================

#[test]
fn test_tui_receives_commands() {
    let (cfg, cache) = create_test_env();
    let (mut r, _) = spawn_tui("test", &cfg, &cache);
    let out = read_until(&mut r, "ls -la", 3000);
    assert!(out.contains("ls -la") && out.contains("pwd") && out.contains("echo hello"));
}

#[test]
fn test_tui_single_command() {
    let (cfg, cache) = create_test_env();
    let (mut r, _) = spawn_tui("single", &cfg, &cache);
    let out = read_until(&mut r, "ls", 3000);
    assert!(out.contains("ls") && out.contains("▶") && !out.contains("pwd"));
}

#[test]
fn test_tui_many_commands() {
    let (cfg, cache) = create_test_env();
    let (mut r, _) = spawn_tui("many", &cfg, &cache);
    let out = read_until(&mut r, "cmd10", 3000);
    assert!(out.contains("cmd1") && out.contains("cmd5") && out.contains("cmd10"));
}

#[test]
fn test_tui_no_explanation() {
    let (cfg, cache) = create_test_env();
    let (mut r, _) = spawn_tui("noexp", &cfg, &cache);
    let out = read_until(&mut r, "whoami", 3000);
    assert!(out.contains("ls") && out.contains("pwd") && out.contains("whoami"));
}

#[test]
fn test_tui_unicode_content() {
    let (cfg, cache) = create_test_env();
    let (mut r, _) = spawn_tui("unicode", &cfg, &cache);
    let out = read_until(&mut r, "世界", 3000);
    assert!(out.contains("🎉") && out.contains("世界"));
}

#[test]
fn test_tui_long_commands() {
    let (cfg, cache) = create_test_env();
    let (mut r, _) = spawn_tui("longcmd", &cfg, &cache);
    let out = read_until(&mut r, "docker", 3000);
    assert!(out.contains("docker run") && out.contains("kubectl"));
}

#[test]
fn test_tui_long_explanations() {
    let (cfg, cache) = create_test_env();
    let (mut r, _) = spawn_tui("longexp", &cfg, &cache);
    let out = read_until(&mut r, "very long explanation", 3000);
    assert!(out.contains("multiple paragraphs"));
}

// ==================== NAVIGATION ====================

#[test]
fn test_arrow_down_moves_selection() {
    let (cfg, cache) = create_test_env();
    let (mut r, mut w) = spawn_tui("test", &cfg, &cache);
    let _ = read_until(&mut r, "ls -la", 2000);
    w.write_all(b"\x1b[B").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let out = read_until(&mut r, "", 500);
    assert!(out.contains("▶"));
}

#[test]
fn test_arrow_up_at_top_stays() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    let before = harness.capture_snapshot().get_selection_marker_line();
    for _ in 0..5 {
        harness.send_arrow_up().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        harness.read_and_process(50).unwrap();
    }
    let after = harness.capture_snapshot().get_selection_marker_line();
    assert_eq!(before, after);
}

#[test]
fn test_arrow_down_at_bottom_stays() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    for _ in 0..10 {
        harness.send_arrow_down().unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }
    harness.read_and_process(100).unwrap();
    let pos1 = harness.capture_snapshot().get_selection_marker_line();
    for _ in 0..5 {
        harness.send_arrow_down().unwrap();
        std::thread::sleep(Duration::from_millis(50));
    }
    harness.read_and_process(100).unwrap();
    let pos2 = harness.capture_snapshot().get_selection_marker_line();
    assert_eq!(pos1, pos2);
}

#[test]
fn test_rapid_navigation() {
    let (cfg, cache) = create_test_env();
    let (mut r, mut w) = spawn_tui("many", &cfg, &cache);
    let _ = read_until(&mut r, "cmd10", 2000);
    for _ in 0..20 {
        w.write_all(b"\x1b[B").unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    for _ in 0..20 {
        w.write_all(b"\x1b[A").unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = read_until(&mut r, "", 300);
    assert!(out.contains("▶"));
}

#[test]
fn test_navigation_through_all_options() {
    let (cfg, cache) = create_test_env();
    let (mut r, mut w) = spawn_tui("many", &cfg, &cache);
    let _ = read_until(&mut r, "cmd10", 2000);

    for _ in 0..9 {
        w.write_all(b"\x1b[B").unwrap();
        std::thread::sleep(Duration::from_millis(80));
    }
    let out = read_until(&mut r, "", 300);
    assert!(out.contains("▶"), "Should have marker after navigation");
}

// ==================== EXECUTION & CANCELLATION ====================

#[test]
fn test_enter_executes_command() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    harness.send_enter().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    harness.read_and_process(200).unwrap();
    let out = harness.get_raw_output();
    assert!(!out.is_empty());
}

#[test]
fn test_escape_cancels() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    harness.send_escape().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    harness.read_and_process(200).unwrap();
    assert!(!harness.capture_snapshot().contains_text("Executing:"));
}

#[test]
fn test_ctrl_c_cancels() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    harness.send_ctrl_c().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    harness.read_and_process(200).unwrap();
    assert!(!harness.capture_snapshot().contains_text("Executing:"));
}

#[test]
fn test_select_and_execute_second() {
    let (cfg, cache) = create_test_env();
    let (mut r, mut w) = spawn_tui("test", &cfg, &cache);
    let _ = read_until(&mut r, "ls -la", 2000);
    w.write_all(b"\x1b[B").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    w.write_all(b"\r").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let out = read_until(&mut r, "", 500);
    assert!(!out.is_empty());
}

// ==================== RENDERING QUALITY ====================

#[test]
fn test_single_selection_marker() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    let snap = harness.capture_snapshot();
    let markers: Vec<_> = snap.lines.iter().filter(|l| l.contains('▶')).collect();
    assert_eq!(markers.len(), 1);
}

#[test]
fn test_no_duplicate_commands() {
    let (cfg, cache) = create_test_env();
    let (mut r, _) = spawn_tui("test", &cfg, &cache);
    let out = read_until(&mut r, "echo hello", 2000);
    let clean = strip_ansi(&out);
    assert!(clean.matches("ls -la").count() <= 2);
    assert!(clean.matches("pwd").count() <= 2);
}

#[test]
fn test_no_alternate_screen_buffer() {
    let (cfg, cache) = create_test_env();
    let (mut r, _) = spawn_tui("test", &cfg, &cache);
    let out = read_until(&mut r, "ls -la", 2000);
    assert!(!out.contains("\x1b[?1049h") && !out.contains("\x1b[?1049l"));
}

#[test]
fn test_header_present() {
    let (cfg, cache) = create_test_env();
    let (mut r, _) = spawn_tui("test", &cfg, &cache);
    let out = read_until(&mut r, "ls -la", 2000);
    assert!(out.contains("select") && out.contains("Enter") && out.contains("cancel"));
}

#[test]
fn test_no_history_flooding() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    let len1 = harness.get_raw_output().len();
    std::thread::sleep(Duration::from_millis(500));
    harness.read_and_process(100).unwrap();
    let len2 = harness.get_raw_output().len();
    assert!((len2 - len1) < 500, "Output grew too much while idle");
}

#[test]
fn test_no_navigation_flooding() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    let initial = harness.get_raw_output().len();
    for _ in 0..5 {
        harness.send_arrow_down().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        harness.read_and_process(50).unwrap();
    }
    let growth = harness.get_raw_output().len() - initial;
    assert!(growth < 5000, "Output grew {} bytes during navigation", growth);
}

// ==================== TERMINAL SIZES ====================

#[test]
fn test_narrow_terminal() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(40, 24, build_cmd("longcmd", &cfg, &cache)).unwrap();
    harness.wait_for_text("docker", 3000).unwrap();
    let snap = harness.capture_snapshot();
    assert!(snap.contains_text("docker"));
}

#[test]
fn test_short_terminal() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 12, build_cmd("single", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls", 2000).unwrap();
    assert!(harness.capture_snapshot().contains_text("ls"));
}

#[test]
fn test_large_terminal() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(120, 40, build_cmd("many", &cfg, &cache)).unwrap();
    harness.wait_for_text("cmd10", 2000).unwrap();
    let snap = harness.capture_snapshot();
    assert!(snap.contains_text("cmd1") && snap.contains_text("cmd10"));
}

// ==================== EDGE CASES ====================

#[test]
fn test_single_option_boundary_nav() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("single", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls", 2000).unwrap();
    for _ in 0..5 {
        harness.send_arrow_up().unwrap();
        harness.send_arrow_down().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        harness.read_and_process(30).unwrap();
    }
    let clean = strip_ansi(&String::from_utf8_lossy(harness.get_raw_output()));
    let header = "↑↓ select · Enter execute · Ctrl+C/Esc cancel";
    assert!(clean.matches(header).count() <= 1);
}

#[test]
fn test_mixed_content_navigation() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("mixed", &cfg, &cache)).unwrap();
    harness.wait_for_text("find", 2000).unwrap();
    for _ in 0..2 {
        harness.send_arrow_down().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        harness.read_and_process(50).unwrap();
    }
    assert!(harness.capture_snapshot().contains_text("▶"));
}

#[test]
fn test_snapshot_consistency() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    let snap1 = harness.capture_snapshot();
    std::thread::sleep(Duration::from_millis(100));
    harness.read_and_process(50).unwrap();
    let snap2 = harness.capture_snapshot();
    assert_eq!(snap1.lines, snap2.lines);
}

#[test]
fn test_selection_marker_moves_correctly() {
    let (cfg, cache) = create_test_env();
    let (mut r, mut w) = spawn_tui("test", &cfg, &cache);
    let _ = read_until(&mut r, "ls -la", 2000);

    w.write_all(b"\x1b[B").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let out1 = read_until(&mut r, "", 300);
    assert!(out1.contains("▶"));

    w.write_all(b"\x1b[A").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let out2 = read_until(&mut r, "", 300);
    assert!(out2.contains("▶"));
}

// ==================== SNAPSHOT TESTS ====================

#[test]
fn test_snapshot_initial_render() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    insta::assert_yaml_snapshot!("initial_render", harness.capture_snapshot());
}

#[test]
fn test_snapshot_navigation() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    let before = harness.capture_snapshot();
    harness.send_arrow_down().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    harness.read_and_process(200).unwrap();
    let after = harness.capture_snapshot();
    assert!(after.contains_text("▶"));
    insta::assert_yaml_snapshot!("nav_before", before);
    insta::assert_yaml_snapshot!("nav_after", after);
}

#[test]
fn test_find_text_positions() {
    let (cfg, cache) = create_test_env();
    let mut harness = TestHarness::new(80, 24, build_cmd("test", &cfg, &cache)).unwrap();
    harness.wait_for_text("ls -la", 2000).unwrap();
    let snap = harness.capture_snapshot();
    let positions = snap.find_text("ls");
    assert!(!positions.is_empty());
}
