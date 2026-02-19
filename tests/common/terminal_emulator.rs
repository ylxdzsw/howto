pub struct TerminalEmulator {
    width: usize,
    height: usize,
    output_buffer: Vec<u8>,
}

impl TerminalEmulator {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            output_buffer: Vec::new(),
        }
    }

    pub fn process(&mut self, data: &[u8]) {
        self.output_buffer.extend_from_slice(data);
    }

    pub fn get_output_text(&self) -> String {
        String::from_utf8_lossy(&self.output_buffer).to_string()
    }

    pub fn get_lines(&self) -> Vec<String> {
        let text = self.get_output_text();
        text.lines()
            .map(|s| {
                let stripped = strip_ansi_codes(s);
                stripped.trim_end().to_string()
            })
            .collect()
    }

    pub fn snapshot(&self) -> TerminalSnapshot {
        let lines = self.get_lines();
        let display_lines: Vec<String> = lines.iter().rev().take(self.height).rev().cloned().collect();

        TerminalSnapshot {
            width: self.width,
            height: self.height,
            lines: display_lines,
        }
    }

    pub fn find_text(&self, text: &str) -> Vec<(usize, usize)> {
        let mut positions = Vec::new();
        let lines = self.get_lines();

        for (row, line) in lines.iter().enumerate() {
            if let Some(col) = line.find(text) {
                positions.push((row, col));
            }
        }

        positions
    }

    pub fn contains_text(&self, text: &str) -> bool {
        self.get_output_text().contains(text)
    }

    pub fn get_cursor_position(&self) -> (usize, usize) {
        (0, 0)
    }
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

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct TerminalSnapshot {
    pub width: usize,
    pub height: usize,
    pub lines: Vec<String>,
}

impl TerminalSnapshot {
    pub fn find_text(&self, text: &str) -> Vec<(usize, usize)> {
        let mut positions = Vec::new();

        for (row, line) in self.lines.iter().enumerate() {
            if let Some(col) = line.find(text) {
                positions.push((row, col));
            }
        }

        positions
    }

    pub fn contains_text(&self, text: &str) -> bool {
        self.lines.iter().any(|line| line.contains(text))
    }

    pub fn get_selection_marker_line(&self) -> Option<usize> {
        self.lines.iter().position(|line| line.contains('▶'))
    }
}

impl std::fmt::Display for TerminalSnapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for line in &self.lines {
            writeln!(f, "{}", line)?;
        }
        Ok(())
    }
}
