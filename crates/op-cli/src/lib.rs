use clap::{Parser, Subcommand};
use op_core::CoreError;

#[derive(Debug, Parser)]
#[command(
    name = "openpencil",
    version,
    about = "Lightweight Rust + Lua 5.4 CLI and MCP server for OpenPencil"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List supported document formats
    Formats {
        /// Output JSON
        #[arg(long)]
        json: bool,
    },
}

pub fn execute(cli: &Cli) -> Result<String, CoreError> {
    match &cli.command {
        Command::Formats { json } => execute_formats(*json),
    }
}

pub fn execute_formats(json: bool) -> Result<String, CoreError> {
    let formats = op_core::supported_formats();
    if json {
        serde_json::to_string_pretty(&formats)
            .map_err(|err| CoreError::NotFound(format!("json serialization error: {err}")))
    } else {
        let lines: Vec<String> = formats
            .iter()
            .map(|fmt| {
                format!(
                    "{} ({}) [read={}, write={}] - {}",
                    fmt.id,
                    fmt.extensions.join(", "),
                    fmt.readable,
                    fmt.writable,
                    fmt.notes
                )
            })
            .collect();
        Ok(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_json_parses_with_fig() {
        let cli = Cli::try_parse_from(["openpencil", "formats", "--json"]).unwrap();
        let out = execute(&cli).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed[0]["id"], "fig");
    }
}
