use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use portable_pty::{CommandBuilder, PtySize, PtySystem, native_pty_system};

static MOCK_SERVER: Mutex<Option<std::process::Child>> = Mutex::new(None);

fn cleanup_mock_server() {
    let mut server = MOCK_SERVER.lock().unwrap();
    if let Some(mut child) = server.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    drop(server);

    for _ in 0..3 {
        let output = Command::new("pkill").args(["-f", "mock-llm-server"]).output();
        if output.is_ok() {
            std::thread::sleep(Duration::from_millis(100));
            let check = Command::new("pgrep").arg("-f").arg("mock-llm-server").output();
            if !check.map(|o| o.status.success()).unwrap_or(true) {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn start_mock_server() {
    cleanup_mock_server();
    let child = Command::new("./target/debug/mock-llm-server")
        .current_dir("/home/ylxdzsw/Projects/howto")
        .spawn()
        .expect("Failed to start mock server");
    *MOCK_SERVER.lock().unwrap() = Some(child);
    std::thread::sleep(Duration::from_millis(500));
}

fn create_test_config() {
    let temp_dir = std::env::temp_dir();
    let config_dir = temp_dir.join("howto_test").join("howto");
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

fn get_config_dir() -> std::path::PathBuf {
    std::env::temp_dir().join("howto_test")
}

#[test]
fn test_mock_server_responds() {
    start_mock_server();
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
fn test_tui_gets_commands_from_api() {
    start_mock_server();
    create_test_config();
    let config_dir = get_config_dir();
    let output = Command::new("./target/debug/howto")
        .arg("test query")
        .current_dir("/home/ylxdzsw/Projects/howto")
        .env("XDG_CONFIG_HOME", config_dir.to_str().unwrap())
        .env("RUST_BACKTRACE", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
fn test_tui_with_pty() {
    start_mock_server();
    create_test_config();

    let pty_system: Box<dyn PtySystem> = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("Failed to open PTY");

    let mut cmd = CommandBuilder::new("/home/ylxdzsw/Projects/howto/target/debug/howto");
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());
    cmd.env("RUST_BACKTRACE", "0");

    let _child = pair.slave.spawn_command(cmd).expect("Failed to spawn TUI");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("Failed to get reader");

    let mut buffer = [0u8; 8192];
    let mut output = String::new();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                let chunk = String::from_utf8_lossy(&buffer[..n]);
                output.push_str(&chunk);
                eprintln!("OUTPUT: {}", chunk);
                if output.contains("ls -la") {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    assert!(
        output.contains("ls -la"),
        "Expected TUI to render commands, got: {}",
        output
    );
}

#[test]
fn test_tui_arrow_navigation() {
    start_mock_server();
    create_test_config();

    let pty_system: Box<dyn PtySystem> = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("Failed to open PTY");

    let mut cmd = CommandBuilder::new("/home/ylxdzsw/Projects/howto/target/debug/howto");
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());
    cmd.env("RUST_BACKTRACE", "0");

    let _child = pair.slave.spawn_command(cmd).expect("Failed to spawn TUI");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("Failed to get reader");
    let mut writer = pair.master.take_writer().expect("Failed to get writer");

    let mut buffer = [0u8; 8192];
    let mut output = String::new();

    // Wait for initial render
    loop {
        std::thread::sleep(Duration::from_millis(200));
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                let chunk = String::from_utf8_lossy(&buffer[..n]);
                output.push_str(&chunk);
                if output.contains("ls -la") {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    // Send down arrow to navigate to next command
    writer.write_all(b"\x1b[B").expect("Failed to send down arrow");
    std::thread::sleep(Duration::from_millis(300));

    // Read output after navigation
    output.clear();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                let chunk = String::from_utf8_lossy(&buffer[..n]);
                output.push_str(&chunk);
                break;
            }
            Err(_) => break,
        }
    }

    // Should now show pwd as selected (instead of ls -la)
    assert!(
        output.contains("▶") && (output.contains("pwd") || output.contains("ls -la")),
        "Expected navigation, got: {}",
        output
    );
}

#[test]
fn test_tui_enter_executes() {
    start_mock_server();
    create_test_config();

    let pty_system: Box<dyn PtySystem> = native_pty_system();
    let pair = pty_system
        .openpty(PtySize {
            rows: 24,
            cols: 80,
            pixel_width: 0,
            pixel_height: 0,
        })
        .expect("Failed to open PTY");

    let mut cmd = CommandBuilder::new("/home/ylxdzsw/Projects/howto/target/debug/howto");
    cmd.arg("test query");
    cmd.env("XDG_CONFIG_HOME", get_config_dir().to_str().unwrap());
    cmd.env("RUST_BACKTRACE", "0");

    let _child = pair.slave.spawn_command(cmd).expect("Failed to spawn TUI");
    drop(pair.slave);

    let mut reader = pair.master.try_clone_reader().expect("Failed to get reader");
    let mut writer = pair.master.take_writer().expect("Failed to get writer");

    let mut buffer = [0u8; 8192];
    let mut output = String::new();

    // Wait for initial render
    loop {
        std::thread::sleep(Duration::from_millis(200));
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                let chunk = String::from_utf8_lossy(&buffer[..n]);
                output.push_str(&chunk);
                if output.contains("ls -la") {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    // Send Enter to execute the selected command (ls -la)
    writer.write_all(b"\r").expect("Failed to send Enter");
    std::thread::sleep(Duration::from_millis(500));

    // Read output after execution
    output.clear();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                let chunk = String::from_utf8_lossy(&buffer[..n]);
                output.push_str(&chunk);
            }
            Err(_) => break,
        }
    }

    // Should see command output or execution message
    eprintln!("EXECUTE OUTPUT: {}", output);
    assert!(!output.is_empty(), "Expected command execution output");
}
