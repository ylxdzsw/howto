use std::collections::HashMap;
use std::env;
#[cfg(not(target_os = "windows"))]
use std::os::unix::process::CommandExt;
use std::process::Command;

use yansi::Paint;

mod cache;
mod config;
mod env_mod;
mod llm;
mod tui;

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

    match tui::interactive_select(&warnings, &result.commands, guardrail_unavailable) {
        Ok(tui::SelectionResult::Execute(cmd)) => {
            println!("\n{} {}", "Executing:".green().bold(), cmd.cyan().bold());
            println!();
            #[cfg(debug_assertions)]
            debug::log_command(&cmd);
            exec_command(&cmd);
        }
        Ok(tui::SelectionResult::Cancel) => {
            return Ok(());
        }
        Err(e) => {
            return Err(e);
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
