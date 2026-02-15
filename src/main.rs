use std::collections::HashMap;
use std::env;
use std::io::{self, Write};
#[cfg(not(target_os = "windows"))]
use std::os::unix::process::CommandExt;
use std::process::Command;

use yansi::Paint;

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

    if result.commands.is_empty() {
        return Err("No commands generated".to_string());
    }

    let (warnings, guardrail_unavailable) = if guardrail {
        let client = LlmClient::new()?;
        let extracted_commands: Vec<String> = result.commands.iter().map(|cmd| cmd.command.clone()).collect();
        let guardrail_results = client.guardrail(&context, &extracted_commands, query);

        match guardrail_results {
            Ok(results) => {
                let warnings = result
                    .commands
                    .iter()
                    .enumerate()
                    .filter_map(|(i, _)| {
                        if i < results.len() && !results[i].0 {
                            Some((i, results[i].1.clone()))
                        } else {
                            None
                        }
                    })
                    .collect();
                (warnings, false)
            }
            Err(_) => (HashMap::new(), true),
        }
    } else {
        (HashMap::new(), false)
    };

    interactive_select(&warnings, &result.commands, guardrail_unavailable)
}

fn interactive_select(
    warnings: &HashMap<usize, String>,
    commands: &[llm::Command],
    guardrail_unavailable: bool,
) -> Result<(), String> {
    use crossterm::event::{self, Event, KeyCode};
    use crossterm::execute;
    use crossterm::terminal::{Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};

    let mut selected = 0;

    execute!(io::stdout(), EnterAlternateScreen).ok();

    loop {
        execute!(io::stdout(), Clear(ClearType::All)).ok();

        if guardrail_unavailable {
            writeln!(
                io::stdout(),
                "{}\n",
                "⚠ WARNING: Guardrail not available - proceeding without safety checks"
                    .yellow()
                    .bold()
            )
            .ok();
        }

        let header = "↑↓ to select, Enter to execute, Ctrl+C to abort";
        writeln!(io::stdout(), "{}\n", header.yellow().bold()).ok();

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

            writeln!(io::stdout(), "{} {}", marker, command_display).ok();

            if !cmd.explanation.is_empty() {
                writeln!(io::stdout(), "   {}", cmd.explanation.dim()).ok();
            }

            if let Some(warning) = warnings.get(&i) {
                writeln!(io::stdout(), "   {} {}", "⚠".red().bold(), warning.red().bold()).ok();
            }

            writeln!(io::stdout()).ok();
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
                    let cmd = &commands[selected].command;
                    if let Some(reason) = warnings.get(&selected) {
                        execute!(io::stdout(), LeaveAlternateScreen).ok();
                        eprintln!("\n{}", "========================================".red().bold());
                        eprintln!("{}", "⚠ WARNING".red().bold());
                        eprintln!("{}\n", "========================================".red().bold());
                        eprintln!("{}", reason);
                        eprintln!("\nProceed anyway? (y/n): ");
                        let mut input = String::new();
                        if io::stdin().read_line(&mut input).ok().is_none() || !input.trim().starts_with('y') {
                            return Ok(());
                        }
                    } else {
                        execute!(io::stdout(), LeaveAlternateScreen).ok();
                    }
                    println!("\n{} {}", "Executing:".green().bold(), cmd.cyan().bold());
                    println!();
                    #[cfg(debug_assertions)]
                    debug::log_command(&cmd);
                    exec_command(&cmd);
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
        .commands
        .first()
        .map(|cmd| cmd.command.clone())
        .ok_or("No command generated")?;

    if guardrail {
        let client = LlmClient::new()?;
        let guardrail_results = client.guardrail(&context, std::slice::from_ref(&command), query)?;
        let (is_safe, reason) = guardrail_results.first().cloned().unwrap_or((true, String::new()));
        if !is_safe {
            eprintln!();
            eprintln!("{}", "========================================".red().bold());
            eprintln!("{}", "🚫 GUARDRAIL REJECTED".red().bold());
            eprintln!("{}\n", "========================================".red().bold());
            eprintln!("{} {}", "Command:".yellow().bold(), command);
            eprintln!("{} {}", "Reason:".yellow().bold(), reason);
            eprintln!();
            return Err("Guardrail check failed".to_string());
        }
    }

    println!("\n{} {}", "Executing:".green().bold(), command.cyan().bold());
    println!();
    exec_command(&command);
}
