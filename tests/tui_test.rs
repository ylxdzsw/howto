use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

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
        "guardrail_reasoning_enabled": false,
        "api_url": "http://127.0.0.1:8765/api/v1/chat/completions"
    }"#;
    std::fs::write(&config_path, config_content).expect("Failed to write test config");
}

fn get_config_dir() -> PathBuf {
    std::env::temp_dir().join("howto_test")
}

fn read_until(reader: &mut Box<dyn Read>, buffer: &mut [u8], marker: &str, timeout_ms: u64) -> String {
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
    let output = std::process::Command::new(howto_path())
        .arg("test query")
        .current_dir(project_root())
        .env("XDG_CONFIG_HOME", config_dir.to_str().unwrap())
        .env("RUST_BACKTRACE", "0")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .output()
        .expect("Failed to run howto");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stdout.contains("ls -la"),
        "Expected TUI to receive commands from API, stdout: {}, stderr: {}",
        stdout,
        stderr
    );
    assert!(!stderr.contains("panic"), "Should not panic, stderr: {}", stderr);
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
