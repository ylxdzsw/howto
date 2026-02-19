use std::io::{Read, Write};
use std::time::Duration;

use portable_pty::{CommandBuilder, PtySize, PtySystem, native_pty_system};

use super::terminal_emulator::{TerminalEmulator, TerminalSnapshot};

pub struct TestHarness {
    reader: Box<dyn Read>,
    writer: Box<dyn Write>,
    emulator: TerminalEmulator,
    output_buffer: Vec<u8>,
}

impl TestHarness {
    pub fn new(width: usize, height: usize, cmd: CommandBuilder) -> Result<Self, String> {
        let pty_system: Box<dyn PtySystem> = native_pty_system();
        let pair = pty_system
            .openpty(PtySize {
                rows: height as u16,
                cols: width as u16,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("Failed to open PTY: {}", e))?;

        let _child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("Failed to spawn command: {}", e))?;

        if let Some(fd) = pair.master.as_raw_fd() {
            unsafe {
                let flags = libc::fcntl(fd, libc::F_GETFL);
                libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
        }

        drop(pair.slave);

        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("Failed to get reader: {}", e))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("Failed to get writer: {}", e))?;

        Ok(Self {
            reader,
            writer,
            emulator: TerminalEmulator::new(width, height),
            output_buffer: Vec::new(),
        })
    }

    pub fn send_key(&mut self, key: &str) -> Result<(), String> {
        self.writer
            .write_all(key.as_bytes())
            .map_err(|e| format!("Failed to send key: {}", e))
    }

    pub fn send_arrow_down(&mut self) -> Result<(), String> {
        self.send_key("\x1b[B")
    }

    pub fn send_arrow_up(&mut self) -> Result<(), String> {
        self.send_key("\x1b[A")
    }

    pub fn send_enter(&mut self) -> Result<(), String> {
        self.send_key("\r")
    }

    pub fn send_ctrl_c(&mut self) -> Result<(), String> {
        self.send_key("\x03")
    }

    pub fn send_escape(&mut self) -> Result<(), String> {
        self.send_key("\x1b")
    }

    pub fn read_and_process(&mut self, timeout_ms: u64) -> Result<usize, String> {
        let mut buffer = [0u8; 8192];
        let start = std::time::Instant::now();
        let mut total_read = 0;

        loop {
            if start.elapsed().as_millis() as u64 > timeout_ms {
                break;
            }

            std::thread::sleep(Duration::from_millis(50));

            match self.reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    self.output_buffer.extend_from_slice(&buffer[..n]);
                    self.emulator.process(&buffer[..n]);
                    total_read += n;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(format!("Read error: {}", e)),
            }
        }

        Ok(total_read)
    }

    pub fn capture_snapshot(&self) -> TerminalSnapshot {
        self.emulator.snapshot()
    }

    pub fn get_lines(&self) -> Vec<String> {
        self.emulator.get_lines()
    }

    pub fn wait_for_text(&mut self, text: &str, timeout_ms: u64) -> Result<(), String> {
        let start = std::time::Instant::now();

        loop {
            if start.elapsed().as_millis() as u64 > timeout_ms {
                return Err(format!(
                    "Timeout waiting for text: '{}'. Current output:\n{}",
                    text,
                    self.get_lines().join("\n")
                ));
            }

            self.read_and_process(100)?;

            if self.emulator.contains_text(text) {
                return Ok(());
            }
        }
    }

    pub fn wait_for_stable(&mut self, duration_ms: u64) -> Result<(), String> {
        let start = std::time::Instant::now();
        let mut last_snapshot = self.capture_snapshot();

        loop {
            if start.elapsed().as_millis() as u64 > duration_ms * 2 {
                return Err("Timeout waiting for stable output".to_string());
            }

            std::thread::sleep(Duration::from_millis(duration_ms));
            self.read_and_process(50)?;

            let current_snapshot = self.capture_snapshot();
            if current_snapshot.lines == last_snapshot.lines {
                return Ok(());
            }
            last_snapshot = current_snapshot;
        }
    }

    pub fn get_raw_output(&self) -> &[u8] {
        &self.output_buffer
    }

    pub fn get_cursor_position(&self) -> (usize, usize) {
        self.emulator.get_cursor_position()
    }

    pub fn find_text(&self, text: &str) -> Vec<(usize, usize)> {
        self.emulator.find_text(text)
    }

    pub fn contains_text(&self, text: &str) -> bool {
        self.emulator.contains_text(text)
    }
}
