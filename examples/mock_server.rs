use std::io::{Read, Write};
use std::net::TcpListener;

fn main() {
    let listener = TcpListener::bind("127.0.0.1:8765").expect("Failed to bind to port 8765");
    println!("Mock LLM server listening on http://127.0.0.1:8765");

    for stream in listener.incoming() {
        let mut stream = stream.expect("Failed to accept connection");
        let mut buffer = [0u8; 4096];
        let n = stream.read(&mut buffer).expect("Failed to read request");
        let request = String::from_utf8_lossy(&buffer[..n]);

        if request.contains("chat/completions") {
            let response = create_mock_response();
            let http_response = format!(
                "HTTP/1.1 200 OK\r\n\
                 Content-Type: application/json\r\n\
                 Content-Length: {}\r\n\
                 Connection: keep-alive\r\n\
                 \r\n\
                 {}",
                response.len(),
                response
            );
            stream
                .write_all(http_response.as_bytes())
                .expect("Failed to write response");
        } else {
            let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(response.as_bytes()).expect("Failed to write response");
        }
    }
}

fn create_mock_response() -> String {
    let body = r#"{
        "choices": [
            {
                "message": {
                    "content": "{\"commands\": [{\"command\": \"ls -la\", \"explanation\": \"List all files with details\"}, {\"command\": \"pwd\", \"explanation\": \"Print working directory\"}, {\"command\": \"echo hello\", \"explanation\": \"Print hello\"}]}"
                }
            }
        ]
    }"#;
    body.to_string()
}
