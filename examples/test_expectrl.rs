use std::time::Duration;

use expectrl::spawn;

fn main() {
    println!("Starting test...");

    let mut p = match spawn("echo hello") {
        Ok(p) => p,
        Err(e) => {
            println!("Failed to spawn: {}", e);
            return;
        }
    };

    println!("Spawned process, waiting for output...");
    p.set_expect_timeout(Some(Duration::from_secs(2)));

    match p.expect("hello") {
        Ok(_) => println!("SUCCESS: Got expected output"),
        Err(e) => println!("FAILED: {}", e),
    }
}
