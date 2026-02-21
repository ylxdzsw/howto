use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

static MOCK_SERVER: OnceLock<u16> = OnceLock::new();

pub fn start_mock_server() -> u16 {
    *MOCK_SERVER.get_or_init(|| {
        let listener = TcpListener::bind("127.0.0.1:0").expect("Failed to bind");
        let port = listener.local_addr().unwrap().port();

        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut buffer = [0u8; 16384];
                let mut total_read = 0;

                loop {
                    let n = match stream.read(&mut buffer[total_read..]) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    total_read += n;

                    if let Some(pos) = buffer[..total_read].windows(4).position(|w| w == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&buffer[..pos]);
                        if let Some(cl) = headers.lines().find_map(|line| {
                            line.to_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|s| s.trim().parse::<usize>().ok())
                        }) {
                            if total_read >= pos + 4 + cl {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }

                let request = String::from_utf8_lossy(&buffer[..total_read]);
                let response = if request.contains("chat/completions") {
                    create_mock_response(&request)
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
                };

                let http_response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    response.len(),
                    response
                );
                let _ = stream.write_all(http_response.as_bytes());
            }
        });
        thread::sleep(Duration::from_millis(50));
        port
    })
}

pub fn get_mock_server_url() -> String {
    format!("http://127.0.0.1:{}/api/v1/chat/completions", start_mock_server())
}

fn create_mock_response(request: &str) -> String {
    let body = if request.contains("\"single\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"ls\", \"explanation\": \"List files\"}]}"}}]}"#
    } else if request.contains("\"many\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"cmd1\", \"explanation\": \"First\"}, {\"command\": \"cmd2\", \"explanation\": \"Second\"}, {\"command\": \"cmd3\", \"explanation\": \"Third\"}, {\"command\": \"cmd4\", \"explanation\": \"Fourth\"}, {\"command\": \"cmd5\", \"explanation\": \"Fifth\"}, {\"command\": \"cmd6\", \"explanation\": \"Sixth\"}, {\"command\": \"cmd7\", \"explanation\": \"Seventh\"}, {\"command\": \"cmd8\", \"explanation\": \"Eighth\"}, {\"command\": \"cmd9\", \"explanation\": \"Ninth\"}, {\"command\": \"cmd10\", \"explanation\": \"Tenth\"}]}"}}]}"#
    } else if request.contains("\"longcmd\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"docker run --rm -it -v $(pwd):/app -w /app node:18 bash -c 'npm install && npm run build && npm test'\", \"explanation\": \"Run docker with npm build\"}, {\"command\": \"kubectl apply -f deployment.yaml -n production --context=prod-cluster\", \"explanation\": \"Apply k8s deployment\"}]}"}}]}"#
    } else if request.contains("\"longexp\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"ls\", \"explanation\": \"This is a very long explanation that spans multiple lines and contains detailed information about what this command does, why you might want to use it, and various edge cases to consider.\\n\\nIt even has multiple paragraphs and line breaks to test how the TUI handles wrapping and display of such content.\"}, {\"command\": \"pwd\", \"explanation\": \"Another command with a long explanation that demonstrates how the TUI handles multiple items with lengthy descriptions.\"}]}"}}]}"#
    } else if request.contains("\"mixed\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"find /var/log -name '*.log' -mtime +30 -exec gzip {} \\;\", \"explanation\": \"Find and compress log files older than 30 days\"}, {\"command\": \"ls\", \"explanation\": \"Short\"}, {\"command\": \"kubectl get pods -A\", \"explanation\": \"List all pods\"}]}"}}]}"#
    } else if request.contains("\"noexp\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"ls\"}, {\"command\": \"pwd\"}, {\"command\": \"whoami\"}]}"}}]}"#
    } else if request.contains("\"unicode\"") {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"echo '🎉 Hello 世界'\", \"explanation\": \"Print unicode emoji and CJK characters: 你好世界 🌍\"}, {\"command\": \"ls Café\", \"explanation\": \"List files in Café directory with accented chars\"}]}"}}]}"#
    } else {
        r#"{"choices":[{"message":{"content":"{\"commands\": [{\"command\": \"ls -la\", \"explanation\": \"List all files with details\"}, {\"command\": \"pwd\", \"explanation\": \"Print working directory\"}, {\"command\": \"echo hello\", \"explanation\": \"Print hello\"}]}"}}]}"#
    };
    body.to_string()
}

pub fn test_connection() -> bool {
    let port = start_mock_server();
    TcpStream::connect(format!("127.0.0.1:{}", port)).is_ok()
}
