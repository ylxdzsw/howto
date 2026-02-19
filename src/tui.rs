use std::collections::HashMap;
use std::io::{self, Write};

use crossterm::cursor::{MoveToColumn, MoveUp};
use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{self, Clear, ClearType};
use yansi::Paint;

use crate::llm::Command;

struct RawModeGuard;

impl RawModeGuard {
    fn new() -> Result<Self, String> {
        terminal::enable_raw_mode().map_err(|e| format!("Failed to enable raw mode: {}", e))?;
        Ok(RawModeGuard)
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
    }
}

pub enum SelectionResult {
    Execute(String),
    Cancel,
}

pub fn interactive_select(
    warnings: &HashMap<usize, String>,
    commands: &[Command],
    guardrail_unavailable: bool,
) -> Result<SelectionResult, String> {
    let mut selected = 0;
    let mut pending_warning: Option<(String, String)> = None;
    let mut previous_line_count = 0;

    let result = (|| -> Result<SelectionResult, String> {
        let _raw_mode = RawModeGuard::new()?;

        previous_line_count = render(warnings, commands, guardrail_unavailable, selected, previous_line_count)?;

        loop {
            if event::poll(std::time::Duration::from_millis(100))
                .map_err(|e| format!("Failed to poll events: {}", e))?
                && let Event::Key(key) = event::read().map_err(|e| format!("Failed to read event: {}", e))?
            {
                match handle_key_event(key, selected, commands.len()) {
                    KeyAction::Select(new_selected) => {
                        selected = new_selected;
                        previous_line_count =
                            render(warnings, commands, guardrail_unavailable, selected, previous_line_count)?;
                    }
                    KeyAction::Execute => {
                        let cmd = commands[selected].command.clone();
                        clear_and_restore_cursor(previous_line_count)?;

                        if let Some(reason) = warnings.get(&selected) {
                            pending_warning = Some((cmd, reason.clone()));
                            return Ok(SelectionResult::Cancel);
                        }
                        return Ok(SelectionResult::Execute(cmd));
                    }
                    KeyAction::Cancel => {
                        clear_and_restore_cursor(previous_line_count)?;
                        return Ok(SelectionResult::Cancel);
                    }
                    KeyAction::None => {}
                }
            }
        }
    })()?;

    if let Some((cmd, reason)) = pending_warning {
        eprintln!("\r\n{}", "========================================".red().bold());
        eprintln!("\r\n{}", "⚠ WARNING".red().bold());
        eprintln!("\r\n{}\r\n", "========================================".red().bold());
        eprintln!("\r\n{}", reason);
        eprintln!("\r\n\r\nProceed anyway? (y/n): ");
        let mut input = String::new();
        if io::stdin().read_line(&mut input).ok().is_none() || !input.trim().starts_with('y') {
            eprintln!("\r\nAborted.");
            return Ok(SelectionResult::Cancel);
        }
        return Ok(SelectionResult::Execute(cmd));
    }

    Ok(result)
}

pub enum KeyAction {
    Select(usize),
    Execute,
    Cancel,
    None,
}

pub fn handle_key_event(key: crossterm::event::KeyEvent, current_selected: usize, num_commands: usize) -> KeyAction {
    match key.code {
        KeyCode::Up => {
            let new_selected = current_selected.saturating_sub(1);
            KeyAction::Select(new_selected)
        }
        KeyCode::Down => {
            let new_selected = (current_selected + 1).min(num_commands.saturating_sub(1));
            KeyAction::Select(new_selected)
        }
        KeyCode::Enter => KeyAction::Execute,
        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => KeyAction::Cancel,
        KeyCode::Esc => KeyAction::Cancel,
        _ => KeyAction::None,
    }
}

fn clear_and_restore_cursor(line_count: usize) -> Result<(), String> {
    let mut stdout = io::stdout();

    if line_count > 0 {
        execute!(stdout, MoveUp(line_count as u16)).map_err(|e| format!("Failed to move cursor up: {}", e))?;
    }

    execute!(stdout, MoveToColumn(0), Clear(ClearType::FromCursorDown))
        .map_err(|e| format!("Failed to clear screen: {}", e))?;
    Ok(())
}

fn render(
    warnings: &HashMap<usize, String>,
    commands: &[Command],
    guardrail_unavailable: bool,
    selected: usize,
    previous_line_count: usize,
) -> Result<usize, String> {
    let mut stdout = io::stdout();
    let mut line_count = 0;

    if previous_line_count > 0 {
        execute!(stdout, MoveUp(previous_line_count as u16)).map_err(|e| format!("Failed to move cursor up: {}", e))?;
    }

    execute!(stdout, MoveToColumn(0), Clear(ClearType::FromCursorDown))
        .map_err(|e| format!("Failed to clear screen: {}", e))?;

    if guardrail_unavailable {
        writeln!(
            stdout,
            "\r\n{}",
            "⚠ WARNING: Guardrail not available - proceeding without safety checks"
                .yellow()
                .bold()
        )
        .map_err(|e| format!("Failed to write warning: {}", e))?;
        line_count += 2;
    }

    let header = "↑↓ to select, Enter to execute, Ctrl+C to abort, Esc to cancel";
    writeln!(stdout, "\r\n{}\r\n", header.yellow().bold()).map_err(|e| format!("Failed to write header: {}", e))?;
    line_count += 3;

    for (i, cmd) in commands.iter().enumerate() {
        let is_selected = i == selected;

        let marker = if is_selected {
            "▶".green().bold()
        } else {
            Paint::new(" ")
        };

        let command_display = if is_selected {
            cmd.command.cyan().bold()
        } else {
            cmd.command.cyan()
        };

        writeln!(stdout, "\r\n{} {}", marker, command_display)
            .map_err(|e| format!("Failed to write command: {}", e))?;
        line_count += 1;

        if !cmd.explanation.is_empty() {
            writeln!(stdout, "\r\n   {}", cmd.explanation.dim())
                .map_err(|e| format!("Failed to write explanation: {}", e))?;
            line_count += 1;
        }

        if let Some(warning) = warnings.get(&i) {
            writeln!(stdout, "\r\n   {} {}", "⚠".red().bold(), warning.red().bold())
                .map_err(|e| format!("Failed to write warning: {}", e))?;
            line_count += 1;
        }

        writeln!(stdout).map_err(|e| format!("Failed to write newline: {}", e))?;
        line_count += 1;
    }

    stdout.flush().map_err(|e| format!("Failed to flush stdout: {}", e))?;

    Ok(line_count)
}
