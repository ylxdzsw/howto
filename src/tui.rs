use std::collections::HashMap;
use std::io::{self, Write};

use crossterm::event::{self, Event, KeyCode, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};
use yansi::Paint;

use crate::llm::Command;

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

    execute!(io::stdout(), EnterAlternateScreen).map_err(|e| format!("Failed to enter alternate screen: {}", e))?;

    let result = (|| -> Result<SelectionResult, String> {
        loop {
            render(warnings, commands, guardrail_unavailable, selected)?;

            if event::poll(std::time::Duration::from_millis(100))
                .map_err(|e| format!("Failed to poll events: {}", e))?
            {
                if let Event::Key(key) = event::read().map_err(|e| format!("Failed to read event: {}", e))? {
                    match handle_key_event(key, selected, commands.len()) {
                        KeyAction::Select(new_selected) => {
                            selected = new_selected;
                        }
                        KeyAction::Execute => {
                            let cmd = commands[selected].command.clone();
                            execute!(io::stdout(), LeaveAlternateScreen)
                                .map_err(|e| format!("Failed to leave alternate screen: {}", e))?;

                            if let Some(reason) = warnings.get(&selected) {
                                eprintln!("\n{}", "========================================".red().bold());
                                eprintln!("{}", "⚠ WARNING".red().bold());
                                eprintln!("{}\n", "========================================".red().bold());
                                eprintln!("{}", reason);
                                eprintln!("\nProceed anyway? (y/n): ");
                                let mut input = String::new();
                                if io::stdin().read_line(&mut input).ok().is_none() || !input.trim().starts_with('y') {
                                    eprintln!("Aborted.");
                                    return Ok(SelectionResult::Cancel);
                                }
                            }
                            return Ok(SelectionResult::Execute(cmd));
                        }
                        KeyAction::Cancel => {
                            execute!(io::stdout(), LeaveAlternateScreen)
                                .map_err(|e| format!("Failed to leave alternate screen: {}", e))?;
                            return Ok(SelectionResult::Cancel);
                        }
                        KeyAction::None => {}
                    }
                }
            }
        }
    })();

    if result.is_err() {
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }

    result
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

fn render(
    warnings: &HashMap<usize, String>,
    commands: &[Command],
    guardrail_unavailable: bool,
    selected: usize,
) -> Result<(), String> {
    execute!(io::stdout(), Clear(ClearType::All)).map_err(|e| format!("Failed to clear screen: {}", e))?;

    if guardrail_unavailable {
        writeln!(
            io::stdout(),
            "{}\n",
            "⚠ WARNING: Guardrail not available - proceeding without safety checks"
                .yellow()
                .bold()
        )
        .map_err(|e| format!("Failed to write warning: {}", e))?;
    }

    let header = "↑↓ to select, Enter to execute, Ctrl+C to abort, Esc to cancel";
    writeln!(io::stdout(), "{}\n", header.yellow().bold()).map_err(|e| format!("Failed to write header: {}", e))?;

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

        writeln!(io::stdout(), "{} {}", marker, command_display)
            .map_err(|e| format!("Failed to write command: {}", e))?;

        if !cmd.explanation.is_empty() {
            writeln!(io::stdout(), "   {}", cmd.explanation.dim())
                .map_err(|e| format!("Failed to write explanation: {}", e))?;
        }

        if let Some(warning) = warnings.get(&i) {
            writeln!(io::stdout(), "   {} {}", "⚠".red().bold(), warning.red().bold())
                .map_err(|e| format!("Failed to write warning: {}", e))?;
        }

        writeln!(io::stdout()).map_err(|e| format!("Failed to write newline: {}", e))?;
    }

    io::stdout()
        .flush()
        .map_err(|e| format!("Failed to flush stdout: {}", e))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::*;

    #[test]
    fn test_selection_result_variants() {
        let execute = SelectionResult::Execute("ls -la".to_string());
        let cancel = SelectionResult::Cancel;

        match execute {
            SelectionResult::Execute(cmd) => assert_eq!(cmd, "ls -la"),
            _ => panic!("Expected Execute variant"),
        }

        match cancel {
            SelectionResult::Cancel => (),
            _ => panic!("Expected Cancel variant"),
        }
    }

    #[test]
    fn test_handle_key_event_up() {
        let key = KeyEvent::new(KeyCode::Up, KeyModifiers::empty());
        let result = handle_key_event(key, 2, 4);
        match result {
            KeyAction::Select(new_selected) => assert_eq!(new_selected, 1),
            _ => panic!("Expected Select action"),
        }
    }

    #[test]
    fn test_handle_key_event_down() {
        let key = KeyEvent::new(KeyCode::Down, KeyModifiers::empty());
        let result = handle_key_event(key, 1, 4);
        match result {
            KeyAction::Select(new_selected) => assert_eq!(new_selected, 2),
            _ => panic!("Expected Select action"),
        }
    }

    #[test]
    fn test_handle_key_event_up_at_min() {
        let key = KeyEvent::new(KeyCode::Up, KeyModifiers::empty());
        let result = handle_key_event(key, 0, 4);
        match result {
            KeyAction::Select(new_selected) => assert_eq!(new_selected, 0),
            _ => panic!("Expected Select action"),
        }
    }

    #[test]
    fn test_handle_key_event_down_at_max() {
        let key = KeyEvent::new(KeyCode::Down, KeyModifiers::empty());
        let result = handle_key_event(key, 3, 4);
        match result {
            KeyAction::Select(new_selected) => assert_eq!(new_selected, 3),
            _ => panic!("Expected Select action"),
        }
    }

    #[test]
    fn test_handle_key_event_enter() {
        let key = KeyEvent::new(KeyCode::Enter, KeyModifiers::empty());
        let result = handle_key_event(key, 1, 4);
        match result {
            KeyAction::Execute => (),
            _ => panic!("Expected Execute action"),
        }
    }

    #[test]
    fn test_handle_key_event_escape() {
        let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::empty());
        let result = handle_key_event(key, 1, 4);
        match result {
            KeyAction::Cancel => (),
            _ => panic!("Expected Cancel action"),
        }
    }

    #[test]
    fn test_handle_key_event_ctrl_c() {
        let key = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        let result = handle_key_event(key, 1, 4);
        match result {
            KeyAction::Cancel => (),
            _ => panic!("Expected Cancel action"),
        }
    }

    #[test]
    fn test_handle_key_event_other_key() {
        let key = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::empty());
        let result = handle_key_event(key, 1, 4);
        match result {
            KeyAction::None => (),
            _ => panic!("Expected None action"),
        }
    }

    #[test]
    fn test_handle_key_event_single_command() {
        let key_up = KeyEvent::new(KeyCode::Up, KeyModifiers::empty());
        let result_up = handle_key_event(key_up, 0, 1);
        match result_up {
            KeyAction::Select(new_selected) => assert_eq!(new_selected, 0),
            _ => panic!("Expected Select action"),
        }

        let key_down = KeyEvent::new(KeyCode::Down, KeyModifiers::empty());
        let result_down = handle_key_event(key_down, 0, 1);
        match result_down {
            KeyAction::Select(new_selected) => assert_eq!(new_selected, 0),
            _ => panic!("Expected Select action"),
        }
    }
}
