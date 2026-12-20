use std::process::ExitCode;

use clap::Parser;

use android2smali::cli::{Cli, init_logging, run};

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    init_logging(cli.verbose, cli.quiet);
    let json = cli.json;

    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            if json {
                let payload = serde_json::json!({
                    "success": false,
                    "error": {
                        "kind": err.kind(),
                        "message": err.to_string(),
                        "exit_code": err.exit_code(),
                    }
                });
                let text =
                    serde_json::to_string_pretty(&payload).unwrap_or_else(|_| err.to_string());
                eprintln!("{text}");
            } else {
                eprintln!("error: {err}");
            }
            ExitCode::from(err.exit_code())
        }
    }
}
