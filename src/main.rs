use std::collections::HashMap;
use std::env;
use std::io::{self, Write};
#[cfg(not(target_os = "windows"))]
use std::os::unix::process::CommandExt;
use std::process::Command;

mod cache;
mod config;
mod env_mod;
mod llm;

#[cfg(debug_assertions)]
mod debug;

use llm::LlmClient;

fn main() {
    #[cfg(debug_assertions)]
    debug::log_session_start();

    let args: Vec<String> = env::args().collect();

    let binary_name = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()))
        .unwrap_or_default();

    let (command, query) = match binary_name.as_str() {
        "howto" => ("howto", args.get(1).cloned().unwrap_or_default()),
        "yolo" => ("yolo", args.get(1).cloned().unwrap_or_default()),
        _ => {
            if args.len() < 2 {
                eprintln!("Usage: howto <query> | yolo <query>");
                eprintln!("  howto - interactive mode, shows options, arrow to select, enter to run");
                eprintln!("  yolo  - execute directly (with guardrail)");
                std::process::exit(1);
            }
            (args[1].as_str(), args[2..].join(" "))
        }
    };

    if query.is_empty() {
        eprintln!("Error: Please provide a query");
        std::process::exit(1);
    }

    let guardrail_enabled = !args.iter().any(|a| a == "--no-guardrail");

    match command {
        "howto" => {
            if let Err(e) = run_howto(&query, guardrail_enabled) {
                eprintln!("Error: {}", e);
                std::process::exit(1);
            }
        }
        "yolo" => {
            if let Err(e) = run_yolo(&query, guardrail_enabled) {
                eprintln!("Error: {}", e);
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!("Unknown command: {}", command);
            eprintln!("Use 'howto' or 'yolo'");
            std::process::exit(1);
        }
    }
}

fn run_howto(query: &str, guardrail: bool) -> Result<(), String> {
    #[cfg(debug_assertions)]
    debug::log_query(query);

    let context = env_mod::build_context();

    #[cfg(debug_assertions)]
    debug::log_prompt(&context);

    let client = LlmClient::new()?;
    let result = client.query(&context, query, false)?;

    let commands: Vec<String> = result
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.to_string())
        .collect();

    if commands.is_empty() {
        return Err("No commands generated".to_string());
    }

    let warnings: HashMap<usize, String> = if guardrail {
        let client = LlmClient::new()?;
        let extracted_commands: Vec<String> = commands.iter().filter_map(|cmd| extract_command(cmd)).collect();
        let guardrail_results = client
            .guardrail(&context, &extracted_commands, query)
            .unwrap_or_else(|_| vec![(true, String::new()); extracted_commands.len()]);
        commands
            .iter()
            .enumerate()
            .filter_map(|(i, _)| {
                if i < guardrail_results.len() && !guardrail_results[i].1.is_empty() {
                    Some((i, guardrail_results[i].1.clone()))
                } else {
                    None
                }
            })
            .collect()
    } else {
        HashMap::new()
    };

    interactive_select(&commands, &warnings)
}

fn interactive_select(commands: &[String], warnings: &HashMap<usize, String>) -> Result<(), String> {
    use crossterm::event::{self, Event, KeyCode};
    use crossterm::execute;
    use crossterm::terminal::{Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};

    let mut selected = 0;

    execute!(io::stdout(), EnterAlternateScreen).ok();

    loop {
        execute!(io::stdout(), Clear(ClearType::All)).ok();
        writeln!(io::stdout(), "↑↓ to select, Enter to execute, Ctrl+C to abort\n").ok();

        for (i, cmd) in commands.iter().enumerate() {
            let marker = if i == selected { "▶" } else { " " };
            let warning = warnings.get(&i).map(|r| format!(" [⚠ {}]", r)).unwrap_or_default();
            writeln!(io::stdout(), "{}{}{}", marker, cmd, warning).ok();
        }

        if event::poll(std::time::Duration::from_millis(100)).unwrap_or(false)
            && let Event::Key(key) = event::read().unwrap_or(Event::Resize(80, 24))
        {
            match key.code {
                KeyCode::Up => {
                    selected = selected.saturating_sub(1);
                }
                KeyCode::Down => {
                    selected = (selected + 1).min(commands.len() - 1);
                }
                KeyCode::Enter => {
                    let selected_cmd = &commands[selected];
                    if let Some(cmd) = extract_command(selected_cmd) {
                        if let Some(reason) = warnings.get(&selected) {
                            eprintln!("\n⚠ WARNING: {}\n", reason);
                            eprintln!("Proceed anyway? (y/n): ");
                            let mut input = String::new();
                            if io::stdin().read_line(&mut input).ok().is_none() || !input.trim().starts_with('y') {
                                execute!(io::stdout(), LeaveAlternateScreen).ok();
                                return Ok(());
                            }
                        }
                        execute!(io::stdout(), LeaveAlternateScreen).ok();
                        println!("\nExecuting: {}\n", cmd);
                        #[cfg(debug_assertions)]
                        debug::log_command(&cmd);
                        exec_command(&cmd);
                    }
                    break Ok(());
                }
                KeyCode::Char('c') if key.modifiers.contains(event::KeyModifiers::CONTROL) => {
                    execute!(io::stdout(), LeaveAlternateScreen).ok();
                    std::process::exit(0);
                }
                _ => {}
            }
        }
    }
}

fn extract_command(line: &str) -> Option<String> {
    let parts: Vec<&str> = line.splitn(2, "  # ").collect();
    if parts.len() == 2 {
        Some(
            parts[0]
                .split_once('.')
                .map(|x| x.1)
                .unwrap_or(parts[0])
                .trim()
                .to_string(),
        )
    } else {
        let cmd = line.trim();
        if cmd.starts_with(|c: char| c.is_ascii_digit()) {
            if let Some(dot_pos) = cmd.find('.') {
                Some(cmd[dot_pos + 1..].trim().to_string())
            } else {
                let parts: Vec<&str> = cmd.split_whitespace().collect();
                if parts.len() >= 2 {
                    Some(parts[1..].join(" "))
                } else {
                    Some(cmd.to_string())
                }
            }
        } else {
            Some(cmd.to_string())
        }
    }
}

fn exec_command(cmd: &str) -> ! {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd").args(["/C", cmd]).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("sh").args(["-c", cmd]).exec();
    }

    std::process::exit(0);
}

fn run_yolo(query: &str, guardrail: bool) -> Result<(), String> {
    let context = env_mod::build_context();

    let client = LlmClient::new()?;
    let result = client.query(&context, query, true)?;

    let command = result
        .lines()
        .next()
        .and_then(extract_command)
        .ok_or("No command generated")?;

    if guardrail {
        println!("Running guardrail check...");
        let client = LlmClient::new()?;
        let guardrail_results = client.guardrail(&context, std::slice::from_ref(&command), query)?;
        let (is_safe, reason) = guardrail_results.first().cloned().unwrap_or((true, String::new()));
        if !is_safe {
            eprintln!();
            eprintln!("========================================");
            eprintln!("🚫 GUARDRAIL REJECTED");
            eprintln!("========================================");
            eprintln!();
            eprintln!("Command: {}", command);
            eprintln!("Reason: {}", reason);
            eprintln!();
            return Err("Guardrail check failed".to_string());
        }
        println!("Guardrail: OK");
    }

    println!("\nExecuting: {}\n", command);
    exec_command(&command);
}
