mod common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use common::test_harness::TestHarness;
use portable_pty::{CommandBuilder, PtySize, PtySystem, native_pty_system};
use serial_test::serial;

static MOCK_SERVER: OnceLock<()> = OnceLock::new();

fn start_mock_server_once() {
    MOCK_SERVER.get_or_init(|| {
        thread::spawn(|| {
            let listener = TcpListener::bind("127.0.0.1:8765").expect("Failed to bind to port 8765");
            for stream in listener.incoming() {
                let mut stream = match stream {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let mut buffer = [0u8; 16384];
                let mut total_read = 0;

                loop {
                    let n = match stream.read(&mut buffer[total_read..]) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(_) => break,
                    };
                    total_read += n;
                    if buffer[..total_read].windows(4).any(|w| w == b"\r\n\r\n") {
                        let body_start = buffer[..total_read].windows(4).position(|w| w == b"\r\n\r\n");
                        if let Some(pos) = body_start {
                            let headers = String::from_utf8_lossy(&buffer[..pos]);
                            if let Some(cl) = headers.lines().find_map(|line| {
                                if line.to_lowercase().starts_with("content-length:") {
                                    Some(line.split(':').nth(1)?.trim().parse::<usize>().ok()?)
                                } else {
                                    None
                                }
                            }) {
                                let body_offset = pos + 4;
                                if total_read >= body_offset + cl {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                }

                let request = String::from_utf8_lossy(&buffer[..total_read]);

                if request.contains("chat/completions") {
                    let response = create_mock_response(&request);
                    let http_response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{}",
                        response.len(),
                        response
                    );
                    let _ = stream.write_all(http_response.as_bytes());
                } else {
                    let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                    let _ = stream.write_all(response.as_bytes());
                }
            }
        });
        thread::sleep(Duration::from_millis(100));
    });
}

fn create_mock_response(request: &str) -> String {
    let body = if request.contains("\"single\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"ls\", \"explanation\": \"List files\"}]}"} }]}"#
    } else if request.contains("\"many\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"cmd1\", \"explanation\": \"First\"}, {\"command\": \"cmd2\", \"explanation\": \"Second\"}, {\"command\": \"cmd3\", \"explanation\": \"Third\"}, {\"command\": \"cmd4\", \"explanation\": \"Fourth\"}, {\"command\": \"cmd5\", \"explanation\": \"Fifth\"}, {\"command\": \"cmd6\", \"explanation\": \"Sixth\"}, {\"command\": \"cmd7\", \"explanation\": \"Seventh\"}, {\"command\": \"cmd8\", \"explanation\": \"Eighth\"}, {\"command\": \"cmd9\", \"explanation\": \"Ninth\"}, {\"command\": \"cmd10\", \"explanation\": \"Tenth\"}]}"} }]}"#
    } else if request.contains("\"longcmd\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"docker run --rm -it -v $(pwd):/app -w /app node:18 bash -c 'npm install && npm run build && npm test'\", \"explanation\": \"Run docker with npm build\"}, {\"command\": \"kubectl apply -f deployment.yaml -n production --context=prod-cluster\", \"explanation\": \"Apply k8s deployment\"}]}"} }]}"#
    } else if request.contains("\"longexp\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"ls\", \"explanation\": \"This is a very long explanation that spans multiple lines and contains detailed information about what this command does, why you might want to use it, and various edge cases to consider.\\n\\nIt even has multiple paragraphs and line breaks to test how the TUI handles wrapping and display of such content.\"}, {\"command\": \"pwd\", \"explanation\": \"Another command with a long explanation that demonstrates how the TUI handles multiple items with lengthy descriptions. The rendering should properly display each item without breaking the layout or causing visual artifacts.\"}]}"} }]}"#
    } else if request.contains("\"mixed\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"find /var/log -name '*.log' -mtime +30 -exec gzip {} \\; && echo 'Compressed old logs'\", \"explanation\": \"Find and compress log files older than 30 days. This command searches the /var/log directory recursively for files ending in .log that were modified more than 30 days ago, then compresses them using gzip.\\n\\nNote: Requires root permissions for some directories.\"}, {\"command\": \"ls\", \"explanation\": \"Short\"}, {\"command\": \"kubectl get pods -A -o jsonpath='{range .items[*]}{.metadata.name}{\\\"\\\\t\\\"}{.status.phase}{\\\"\\\\n\\\"}{end}' | grep Running\", \"explanation\": \"List all running pods across namespaces using jsonpath output format for cleaner display.\"}]}"} }]}"#
    } else {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"ls -la\", \"explanation\": \"List all files with details\"}, {\"command\": \"pwd\", \"explanation\": \"Print working directory\"}, {\"command\": \"echo hello\", \"explanation\": \"Print hello\"}]}"} }]}"#
    };
    body.to_string()
}

fn project_root() -> PathBuf {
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
}

fn howto_path() -> PathBuf {
    project_root().join("target/debug/howto")
}

fn create_test_config() {
    let config_dir = std::env::temp_dir().join("howto_test").join("howto");
    std::fs::create_dir_all(&config_dir).expect("Failed to create test config dir");
    let config_path = config_dir.join("config.json");
    let config_content = r#"{
        "api_key": "test-key",
        "model": "test/model",
        "reasoning_enabled": false,
        "guardrail_enabled": true,
        "guardrail_reasoning_enabled": false,
        "api_url": "http://127.0.0.1:8765/api/v1/chat/completions"
    }"#;
    std::fs::write(&config_path, config_content).expect("Failed to write test config");
}

fn get_config_dir() -> PathBuf {
    std::env::temp_dir().join("howto_test")
}

fn read_until<R: Read>(reader: &mut R, buffer: &mut [u8], marker: &str, timeout_ms: u64) -> String {
    let mut output = String::new();
    let start = std::time::Instant::now();

    loop {
        if start.elapsed().as_millis() as u64 > timeout_ms {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        match reader.read(buffer) {
            Ok(0) => break,
            Ok(n) => {
                let chunk = String::from_utf8_lossy(&buffer[..n]);
                output.push_str(&chunk);
                if marker.is_empty() || output.contains(marker) {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    output
}

fn spawn_tui(query: &str) -> (Box<dyn Read>, Box<dyn Write>) {
    let pty_system: Box<dyn PtySystem> = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("Failed to open PTY");

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg(query);
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());
    cmd.env("RUST_BACKTRACE", "0");

    let _child = pair.slave.spawn_command(cmd).expect("Failed to spawn TUI");
    drop(pair.slave);

    let reader = pair.master.try_clone_reader().expect("Failed to get reader");
    let writer = pair.master.take_writer().expect("Failed to get writer");

    (reader, writer)
}

#[test]
fn test_mock_server_responds() {
    start_mock_server_once();
    let mut stream = TcpStream::connect("127.0.0.1:8765").expect("Failed to connect");
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
    let request = "POST /api/v1/chat/completions HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: 10\r\n\r\n{\"test\":1}";
    stream.write_all(request.as_bytes()).expect("Failed to write");
    let mut response = [0u8; 1024];
    let n = stream.read(&mut response).expect("Failed to read");
    let response_str = String::from_utf8_lossy(&response[..n]);
    assert!(
        response_str.contains("200 OK"),
        "Expected 200 OK, got: {}",
        response_str
    );
}

#[test]
#[serial]
fn test_tui_gets_commands_from_api() {
    start_mock_server_once();
    create_test_config();
    let config_dir = get_config_dir();

    let pty_system: Box<dyn PtySystem> = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("Failed to open PTY");

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", config_dir.to_str().unwrap());
    cmd.env("RUST_BACKTRACE", "0");

    let _child = pair.slave.spawn_command(cmd).expect("Failed to spawn TUI");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("Failed to get reader");
    let mut buffer = [0u8; 8192];

    let output = read_until(&mut reader, &mut buffer, "ls -la", 3000);

    assert!(
        output.contains("ls -la"),
        "Expected TUI to receive commands from API, got: {}",
        output
    );
    assert!(!output.contains("panic"), "Should not panic, got: {}", output);
}

#[test]
fn test_portable_pty_echo() {
    let pty_system: Box<dyn PtySystem> = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("Failed to open PTY");

    let mut cmd = CommandBuilder::new("echo");
    cmd.arg("hello");

    let _child = pair.slave.spawn_command(cmd).expect("Failed to spawn command");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("Failed to get reader");

    let mut buffer = [0u8; 1024];
    let n = reader.read(&mut buffer).expect("Failed to read");
    let output = String::from_utf8_lossy(&buffer[..n]);

    assert!(output.contains("hello"), "Expected 'hello' in output, got: {}", output);
}

#[test]
#[serial]
fn test_tui_with_pty() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, _writer) = spawn_tui("test query");
    let mut buffer = [0u8; 8192];

    let output = read_until(&mut reader, &mut buffer, "ls -la", 3000);

    assert!(
        output.contains("ls -la"),
        "Expected TUI to render commands, got: {}",
        output
    );
}

#[test]
#[serial]
fn test_tui_arrow_navigation() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 8192];

    let _initial = read_until(&mut reader, &mut buffer, "ls -la", 3000);

    writer.write_all(b"\x1b[B").expect("Failed to send down arrow");
    std::thread::sleep(Duration::from_millis(300));

    let output = read_until(&mut reader, &mut buffer, "", 500);

    assert!(
        output.contains("▶") && (output.contains("pwd") || output.contains("ls -la")),
        "Expected navigation, got: {}",
        output
    );
}

#[test]
#[serial]
fn test_tui_enter_executes() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 8192];

    let _initial = read_until(&mut reader, &mut buffer, "ls -la", 3000);

    writer.write_all(b"\r").expect("Failed to send Enter");
    std::thread::sleep(Duration::from_millis(500));

    let output = read_until(&mut reader, &mut buffer, "", 500);

    assert!(!output.is_empty(), "Expected command execution output");
}

#[test]
#[serial]
fn test_tui_repeated_arrow_navigation() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 8192];

    let _initial = read_until(&mut reader, &mut buffer, "ls -la", 3000);

    for _ in 0..3 {
        writer.write_all(b"\x1b[B").expect("Failed to send down arrow");
        std::thread::sleep(Duration::from_millis(150));
    }

    writer.write_all(b"\x1b[A").expect("Failed to send up arrow");
    std::thread::sleep(Duration::from_millis(150));

    let output = read_until(&mut reader, &mut buffer, "", 500);

    assert!(output.contains("▶"), "Expected selection marker, got: {}", output);
}

#[test]
#[serial]
fn test_tui_ctrl_c_cancellation() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 8192];

    let _initial = read_until(&mut reader, &mut buffer, "ls -la", 3000);

    writer.write_all(b"\x03").expect("Failed to send Ctrl+C");
    std::thread::sleep(Duration::from_millis(500));

    let output = read_until(&mut reader, &mut buffer, "", 500);

    assert!(
        !output.contains("Executing:"),
        "Should not execute after Ctrl+C, got: {}",
        output
    );
}

#[test]
#[serial]
fn test_tui_escape_cancellation() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 8192];

    let _initial = read_until(&mut reader, &mut buffer, "ls -la", 3000);

    writer.write_all(b"\x1b").expect("Failed to send Escape");
    std::thread::sleep(Duration::from_millis(500));

    let output = read_until(&mut reader, &mut buffer, "", 500);

    assert!(
        !output.contains("Executing:"),
        "Should not execute after Escape, got: {}",
        output
    );
}

#[test]
#[serial]
fn test_tui_single_option() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, _writer) = spawn_tui("single");
    let mut buffer = [0u8; 8192];

    let output = read_until(&mut reader, &mut buffer, "ls", 3000);

    assert!(output.contains("ls"), "Expected single command, got: {}", output);
    assert!(output.contains("▶"), "Expected selection marker, got: {}", output);
}

#[test]
#[serial]
fn test_tui_many_options() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, _writer) = spawn_tui("many");
    let mut buffer = [0u8; 8192];

    let output = read_until(&mut reader, &mut buffer, "cmd10", 3000);

    assert!(output.contains("cmd1"), "Expected cmd1, got: {}", output);
    assert!(output.contains("cmd10"), "Expected cmd10, got: {}", output);
}

#[test]
#[serial]
fn test_tui_boundary_navigation_top() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 8192];

    let _initial = read_until(&mut reader, &mut buffer, "ls -la", 3000);

    for _ in 0..5 {
        writer.write_all(b"\x1b[A").expect("Failed to send up arrow");
        std::thread::sleep(Duration::from_millis(100));
    }

    let output = read_until(&mut reader, &mut buffer, "", 500);

    assert!(
        output.contains("▶"),
        "Expected selection marker at top, got: {}",
        output
    );
}

#[test]
#[serial]
fn test_tui_boundary_navigation_bottom() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 8192];

    let _initial = read_until(&mut reader, &mut buffer, "ls -la", 3000);

    for _ in 0..10 {
        writer.write_all(b"\x1b[B").expect("Failed to send down arrow");
        std::thread::sleep(Duration::from_millis(100));
    }

    let output = read_until(&mut reader, &mut buffer, "", 500);

    assert!(
        output.contains("▶"),
        "Expected selection marker at bottom, got: {}",
        output
    );
}

#[test]
#[serial]
fn test_tui_long_command_rendering() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, _writer) = spawn_tui("longcmd");
    let mut buffer = [0u8; 8192];

    let output = read_until(&mut reader, &mut buffer, "docker", 3000);

    assert!(
        output.contains("docker run"),
        "Expected docker command, got: {}",
        output
    );
    assert!(output.contains("kubectl"), "Expected kubectl command, got: {}", output);
}

#[test]
#[serial]
fn test_tui_long_explanation_rendering() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, _writer) = spawn_tui("longexp");
    let mut buffer = [0u8; 8192];

    let output = read_until(&mut reader, &mut buffer, "very long explanation", 3000);

    assert!(
        output.contains("very long explanation"),
        "Expected long explanation, got: {}",
        output
    );
    assert!(
        output.contains("multiple paragraphs"),
        "Expected multi-line content, got: {}",
        output
    );
}

#[test]
#[serial]
fn test_tui_mixed_content_rendering() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("mixed");
    let mut buffer = [0u8; 8192];

    let output = read_until(&mut reader, &mut buffer, "find", 3000);

    assert!(
        output.contains("find /var/log"),
        "Expected find command, got: {}",
        output
    );
    assert!(output.contains("Short"), "Expected short explanation, got: {}", output);
    assert!(
        output.contains("kubectl get pods"),
        "Expected kubectl command, got: {}",
        output
    );

    writer.write_all(b"\x1b[B").expect("Failed to send down arrow");
    std::thread::sleep(Duration::from_millis(200));

    let nav_output = read_until(&mut reader, &mut buffer, "", 500);

    assert!(
        nav_output.contains("▶"),
        "Expected selection marker after navigation, got: {}",
        nav_output
    );
}

#[test]
#[serial]
fn test_tui_navigation_through_many_options() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("many");
    let mut buffer = [0u8; 8192];

    let _initial = read_until(&mut reader, &mut buffer, "cmd10", 3000);

    for _ in 0..5 {
        writer.write_all(b"\x1b[B").expect("Failed to send down arrow");
        std::thread::sleep(Duration::from_millis(100));
    }

    writer.write_all(b"\x1b[A").expect("Failed to send up arrow");
    std::thread::sleep(Duration::from_millis(100));
    writer.write_all(b"\x1b[A").expect("Failed to send up arrow");
    std::thread::sleep(Duration::from_millis(200));

    let output = read_until(&mut reader, &mut buffer, "", 500);

    assert!(output.contains("▶"), "Expected selection marker, got: {}", output);
}

#[test]
#[serial]
fn test_tui_rapid_navigation() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 8192];

    let _initial = read_until(&mut reader, &mut buffer, "ls -la", 3000);

    for _ in 0..20 {
        writer.write_all(b"\x1b[B").expect("Failed to send down arrow");
        std::thread::sleep(Duration::from_millis(30));
    }

    for _ in 0..20 {
        writer.write_all(b"\x1b[A").expect("Failed to send up arrow");
        std::thread::sleep(Duration::from_millis(30));
    }

    let output = read_until(&mut reader, &mut buffer, "", 500);

    assert!(
        output.contains("▶"),
        "Expected selection marker after rapid navigation, got: {}",
        output
    );
}

fn strip_ansi_codes(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if let Some(&next) = chars.peek() {
                if next == '[' {
                    chars.next();
                    while let Some(&ch) = chars.peek() {
                        chars.next();
                        if ch.is_ascii_alphabetic() {
                            break;
                        }
                    }
                    continue;
                }
            }
        } else {
            result.push(c);
        }
    }
    result
}

fn count_selection_markers(output: &str) -> usize {
    let stripped = strip_ansi_codes(output);
    stripped.matches("▶").count()
}

fn extract_visible_commands(output: &str) -> Vec<String> {
    let stripped = strip_ansi_codes(output);
    stripped
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with("▶") || trimmed.starts_with(' ') {
                let cmd = trimmed.trim_start_matches('▶').trim_start();
                if !cmd.is_empty() && !cmd.starts_with("to select") {
                    Some(cmd.to_string())
                } else {
                    None
                }
            } else {
                None
            }
        })
        .collect()
}

#[test]
#[serial]
fn test_tui_rendering_quality_no_duplicates() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, _writer) = spawn_tui("test query");
    let mut buffer = [0u8; 16384];

    let output = read_until(&mut reader, &mut buffer, "echo hello", 3000);
    let stripped = strip_ansi_codes(&output);

    let ls_count = stripped.matches("ls -la").count();
    let pwd_count = stripped.matches("pwd").count();
    let echo_count = stripped.matches("echo hello").count();

    assert!(
        ls_count <= 2,
        "ls -la should appear at most twice (once per render cycle), found {} times. Output:\n{}",
        ls_count,
        stripped
    );
    assert!(
        pwd_count <= 2,
        "pwd should appear at most twice, found {} times. Output:\n{}",
        pwd_count,
        stripped
    );
    assert!(
        echo_count <= 2,
        "echo hello should appear at most twice, found {} times. Output:\n{}",
        echo_count,
        stripped
    );
}

#[test]
#[serial]
fn test_tui_single_selection_marker() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 16384];

    let _initial = read_until(&mut reader, &mut buffer, "echo hello", 3000);

    let marker_count = count_selection_markers(&String::from_utf8_lossy(&buffer));
    assert!(
        marker_count >= 1,
        "Expected at least one selection marker, found {}. Output:\n{}",
        marker_count,
        String::from_utf8_lossy(&buffer)
    );

    for _ in 0..3 {
        writer.write_all(b"\x1b[B").expect("Failed to send down arrow");
        std::thread::sleep(Duration::from_millis(200));
    }

    let mut buffer2 = [0u8; 16384];
    let output = read_until(&mut reader, &mut buffer2, "", 500);

    let visible_commands = extract_visible_commands(&output);
    assert!(
        visible_commands.len() >= 2,
        "Expected at least 2 visible commands, found: {:?}",
        visible_commands
    );
}

#[test]
#[serial]
fn test_tui_rendering_no_garbage_sequences() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, _writer) = spawn_tui("test query");
    let mut buffer = [0u8; 16384];

    let output = read_until(&mut reader, &mut buffer, "echo hello", 3000);

    assert!(
        !output.contains("\x1b[?1049h"),
        "Should not use alternate screen buffer. Output contained alternate screen sequence."
    );
    assert!(
        !output.contains("\x1b[?1049l"),
        "Should not use alternate screen buffer. Output contained alternate screen restore sequence."
    );

    assert!(
        output.contains("ls -la"),
        "Expected to find 'ls -la' in output. Got:\n{}",
        output
    );
}

#[test]
#[serial]
fn test_tui_navigation_updates_selection() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 16384];

    let initial = read_until(&mut reader, &mut buffer, "echo hello", 3000);
    let initial_commands = extract_visible_commands(&initial);

    writer.write_all(b"\x1b[B").expect("Failed to send down arrow");
    std::thread::sleep(Duration::from_millis(300));

    let mut buffer2 = [0u8; 16384];
    let after_nav = read_until(&mut reader, &mut buffer2, "", 500);
    let nav_commands = extract_visible_commands(&after_nav);

    assert!(
        !nav_commands.is_empty(),
        "Expected visible commands after navigation. Got:\n{}",
        after_nav
    );

    let first_cmd_selected = initial_commands.first().map(|s| s.as_str()).unwrap_or("");
    let second_cmd_selected = nav_commands.first().map(|s| s.as_str()).unwrap_or("");

    assert!(
        first_cmd_selected != second_cmd_selected || initial_commands != nav_commands,
        "Selection should change after down arrow. Before: {:?}, After: {:?}",
        initial_commands,
        nav_commands
    );
}

#[test]
#[serial]
fn test_tui_cursor_at_start_of_lines() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, _writer) = spawn_tui("test query");
    let mut buffer = [0u8; 16384];

    let output = read_until(&mut reader, &mut buffer, "echo hello", 3000);
    let stripped = strip_ansi_codes(&output);

    for line in stripped.lines() {
        if line.contains("ls -la") || line.contains("pwd") || line.contains("echo hello") {
            let trimmed = line.trim_start();
            assert!(
                trimmed.starts_with("▶")
                    || trimmed.starts_with("ls")
                    || trimmed.starts_with("pwd")
                    || trimmed.starts_with("echo"),
                "Line should start at column 0 (after trim), but got: '{}'",
                line
            );
        }
    }
}

#[test]
#[serial]
fn test_tui_rendering_stability_under_navigation() {
    start_mock_server_once();
    create_test_config();

    let (mut reader, mut writer) = spawn_tui("test query");
    let mut buffer = [0u8; 16384];

    let _initial = read_until(&mut reader, &mut buffer, "echo hello", 3000);

    for i in 0..10 {
        writer.write_all(b"\x1b[B").expect("Failed to send down arrow");
        std::thread::sleep(Duration::from_millis(150));

        let mut buf = [0u8; 4096];
        let _ = read_until(&mut reader, &mut buf, "", 200);

        writer.write_all(b"\x1b[A").expect("Failed to send up arrow");
        std::thread::sleep(Duration::from_millis(150));

        let mut buf2 = [0u8; 4096];
        let output = read_until(&mut reader, &mut buf2, "", 200);

        let stripped = strip_ansi_codes(&output);
        let marker_count = stripped.matches("▶").count();

        assert!(
            marker_count >= 1,
            "After {} navigation cycles, expected at least one marker. Got: {}",
            i + 1,
            stripped
        );
    }
}

// ==================== NEW SNAPSHOT TESTS ====================

#[test]
#[serial]
fn test_tui_snapshot_initial_render() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");

    let snapshot = harness.capture_snapshot();
    insta::assert_yaml_snapshot!("initial_render", snapshot);
}

#[test]
#[serial]
fn test_tui_snapshot_navigation() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");
    let snapshot1 = harness.capture_snapshot();

    harness.send_arrow_down().expect("Failed to send arrow");
    harness.wait_for_stable(200).expect("Output didn't stabilize");
    let snapshot2 = harness.capture_snapshot();

    assert_ne!(
        snapshot1.lines, snapshot2.lines,
        "Terminal state should change after navigation"
    );

    let marker_line1 = snapshot1.get_selection_marker_line();
    let marker_line2 = snapshot2.get_selection_marker_line();

    assert!(marker_line1.is_some(), "Should have selection marker initially");
    assert!(marker_line2.is_some(), "Should have selection marker after navigation");
    assert_ne!(marker_line1, marker_line2, "Selection marker should move");

    insta::assert_yaml_snapshot!("navigation_before", snapshot1);
    insta::assert_yaml_snapshot!("navigation_after", snapshot2);
}

#[test]
#[serial]
fn test_tui_no_history_flooding() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");

    let raw_output1 = harness.get_raw_output().to_vec();
    let len1 = raw_output1.len();

    std::thread::sleep(Duration::from_millis(500));
    harness.read_and_process(100).expect("Failed to read");

    let raw_output2 = harness.get_raw_output().to_vec();
    let len2 = raw_output2.len();

    let output_growth = len2 - len1;
    let max_allowed_growth = 500;

    assert!(
        output_growth < max_allowed_growth,
        "Output grew by {} bytes after idle, suggesting history flooding. Expected < {} bytes",
        output_growth,
        max_allowed_growth
    );
}

#[test]
#[serial]
fn test_tui_navigation_no_flooding() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");

    let initial_len = harness.get_raw_output().len();

    for _ in 0..5 {
        harness.send_arrow_down().expect("Failed to send arrow");
        std::thread::sleep(Duration::from_millis(200));
        harness.read_and_process(100).expect("Failed to read");
    }

    let final_len = harness.get_raw_output().len();
    let total_growth = final_len - initial_len;
    let max_expected_growth = 5000;

    assert!(
        total_growth < max_expected_growth,
        "Output grew by {} bytes during navigation, suggesting excessive redraw. Expected < {} bytes",
        total_growth,
        max_expected_growth
    );
}

#[test]
#[serial]
fn test_tui_terminal_state_structure() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");

    let snapshot = harness.capture_snapshot();

    assert_eq!(snapshot.width, 80, "Width should be 80");
    assert_eq!(snapshot.height, 24, "Height should be 24");

    assert!(snapshot.contains_text("ls -la"), "Should contain 'ls -la'");
    assert!(snapshot.contains_text("pwd"), "Should contain 'pwd'");
    assert!(snapshot.contains_text("echo hello"), "Should contain 'echo hello'");

    let marker_lines: Vec<_> = snapshot
        .lines
        .iter()
        .enumerate()
        .filter(|(_, line): &(_, &String)| line.contains('▶'))
        .collect();

    assert_eq!(
        marker_lines.len(),
        1,
        "Should have exactly one selection marker, found at lines: {:?}",
        marker_lines
    );
}

#[test]
#[serial]
fn test_tui_complete_user_flow() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");
    let snap1 = harness.capture_snapshot();
    insta::assert_yaml_snapshot!("flow_step1_initial", snap1);

    harness.send_arrow_down().expect("Failed to send arrow");
    harness.wait_for_stable(200).expect("Output didn't stabilize");
    let snap2 = harness.capture_snapshot();
    assert!(
        snap2.contains_text("▶"),
        "Should have selection marker after down arrow"
    );
    insta::assert_yaml_snapshot!("flow_step2_down", snap2);

    harness.send_arrow_up().expect("Failed to send arrow");
    harness.wait_for_stable(200).expect("Output didn't stabilize");
    let snap3 = harness.capture_snapshot();
    insta::assert_yaml_snapshot!("flow_step3_up", snap3);

    harness.send_enter().expect("Failed to send enter");
    std::thread::sleep(Duration::from_millis(500));
    harness.read_and_process(500).expect("Failed to read output");
    let snap4 = harness.capture_snapshot();
    insta::assert_yaml_snapshot!("flow_step4_execute", snap4);
}

#[test]
#[serial]
fn test_tui_cell_level_details() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");

    let snapshot = harness.capture_snapshot();

    let marker_pos = snapshot.find_text("▶");
    assert!(!marker_pos.is_empty(), "Should find selection marker");

    let (row, col) = marker_pos[0];
    assert!(row < 24, "Marker row should be within terminal height");
    assert!(col < 80, "Marker column should be within terminal width");

    let line_with_marker = &snapshot.lines[row];
    assert!(
        line_with_marker.contains("ls -la") || line_with_marker.contains("pwd") || line_with_marker.contains("echo"),
        "Marker line should contain a command"
    );
}

#[test]
#[serial]
fn test_tui_cancel_with_escape() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");
    let _before_cancel = harness.capture_snapshot();

    harness.send_escape().expect("Failed to send escape");
    std::thread::sleep(Duration::from_millis(500));
    harness.read_and_process(500).expect("Failed to read");

    let after_cancel = harness.capture_snapshot();

    assert!(
        !after_cancel.contains_text("Executing:"),
        "Should not execute after Escape"
    );
}

#[test]
#[serial]
fn test_tui_cancel_with_ctrl_c() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");

    harness.send_ctrl_c().expect("Failed to send ctrl+c");
    std::thread::sleep(Duration::from_millis(500));
    harness.read_and_process(500).expect("Failed to read");

    let after_cancel = harness.capture_snapshot();

    assert!(
        !after_cancel.contains_text("Executing:"),
        "Should not execute after Ctrl+C"
    );
}

#[test]
#[serial]
fn test_tui_long_command_wrapping() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("longcmd");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("docker", 3000).expect("TUI didn't render");

    let snapshot = harness.capture_snapshot();

    assert!(snapshot.contains_text("docker run"), "Should contain docker command");
    assert!(snapshot.contains_text("kubectl"), "Should contain kubectl command");

    insta::assert_yaml_snapshot!("long_commands", snapshot);
}

#[test]
#[serial]
fn test_tui_single_option_press_up_no_duplicate_header() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("single");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls", 3000).expect("TUI didn't render");

    for _ in 0..3 {
        harness.send_arrow_up().expect("Failed to send up arrow");
        std::thread::sleep(Duration::from_millis(200));
        harness.read_and_process(100).expect("Failed to read");
    }

    let final_snapshot = harness.capture_snapshot();
    let final_output = strip_ansi_codes(&final_snapshot.lines.join("\n"));
    let header_full = "↑↓ select · Enter execute · Ctrl+C/Esc cancel";
    let header_count = final_output.matches(header_full).count();

    assert_eq!(
        header_count, 1,
        "Full header should appear exactly once, but found {} times. Output:\n{}",
        header_count, final_output
    );
}

#[test]
#[serial]
fn test_tui_single_option_press_down() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("single");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls", 3000).expect("TUI didn't render");

    let initial_len = harness.get_raw_output().len();

    for _ in 0..3 {
        harness.send_arrow_down().expect("Failed to send down arrow");
        std::thread::sleep(Duration::from_millis(200));
        harness.read_and_process(100).expect("Failed to read");
    }

    let final_len = harness.get_raw_output().len();
    let growth = final_len - initial_len;

    assert!(
        growth < 1000,
        "Output should not grow significantly when pressing down on single option. Grew by {} bytes. Output:\n{}",
        growth,
        strip_ansi_codes(&String::from_utf8_lossy(harness.get_raw_output()).to_string())
    );
}

#[test]
#[serial]
fn test_tui_two_options_press_up_at_top() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");
    let initial_snapshot = harness.capture_snapshot();
    let initial_marker_line = initial_snapshot.get_selection_marker_line();

    for _ in 0..3 {
        harness.send_arrow_up().expect("Failed to send up arrow");
        std::thread::sleep(Duration::from_millis(200));
        harness.read_and_process(100).expect("Failed to read");
    }

    let final_snapshot = harness.capture_snapshot();
    let final_marker_line = final_snapshot.get_selection_marker_line();

    assert_eq!(
        initial_marker_line, final_marker_line,
        "Selection marker should stay at top when pressing up at top"
    );
}

#[test]
#[serial]
fn test_tui_two_options_press_down_at_bottom() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls -la", 3000).expect("TUI didn't render");

    harness.send_arrow_down().expect("Failed to send down");
    harness.wait_for_stable(200).expect("Output didn't stabilize");

    let after_first_down = harness.capture_snapshot();
    let marker_after_first = after_first_down.get_selection_marker_line();

    for _ in 0..3 {
        harness.send_arrow_down().expect("Failed to send down arrow");
        std::thread::sleep(Duration::from_millis(200));
        harness.read_and_process(100).expect("Failed to read");
    }

    let final_snapshot = harness.capture_snapshot();
    let final_marker = final_snapshot.get_selection_marker_line();

    assert_eq!(
        marker_after_first, final_marker,
        "Selection marker should stay at bottom when pressing down at bottom"
    );
}

#[test]
#[serial]
fn test_tui_no_duplicate_header_on_boundary_navigation() {
    start_mock_server_once();
    create_test_config();

    let mut cmd = CommandBuilder::new(howto_path());
    cmd.arg("single");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());

    let mut harness = TestHarness::new(80, 24, cmd).expect("Failed to create harness");

    harness.wait_for_text("ls", 3000).expect("TUI didn't render");

    for _ in 0..5 {
        harness.send_arrow_up().expect("Failed to send up arrow");
        std::thread::sleep(Duration::from_millis(150));
        harness.send_arrow_down().expect("Failed to send down arrow");
        std::thread::sleep(Duration::from_millis(150));
    }

    let final_output = strip_ansi_codes(&String::from_utf8_lossy(harness.get_raw_output()).to_string());

    let full_header = "↑↓ select · Enter execute · Ctrl+C/Esc cancel";
    let occurrences: Vec<_> = final_output.match_indices(full_header).collect();
    assert!(
        occurrences.len() <= 1,
        "Full header should not be duplicated. Found {} occurrences.\nFull output:\n{}",
        occurrences.len(),
        final_output
    );
}
