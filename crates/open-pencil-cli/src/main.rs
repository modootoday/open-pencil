use std::io::Write as _;
use std::process::ExitCode;

use clap::Parser as _;

const CLI_STACK_BYTES: usize = 8 * 1024 * 1024;

fn run_with_large_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let handle = std::thread::Builder::new()
        .name("openpencil-cli".to_owned())
        .stack_size(CLI_STACK_BYTES)
        .spawn(f)
        .ok()?;
    handle.join().ok()
}

fn is_studio_command(cli: &open_pencil_cli::Cli) -> bool {
    #[cfg(feature = "studio")]
    if matches!(cli.command, open_pencil_cli::Command::Studio { .. }) {
        return true;
    }
    #[cfg(not(feature = "studio"))]
    let _ = cli;
    false
}

fn main() -> ExitCode {
    let Some(cli) = run_with_large_stack(|| Box::new(open_pencil_cli::Cli::parse())) else {
        let _ = writeln!(std::io::stderr().lock(), "error: failed to run CLI thread");
        return ExitCode::FAILURE;
    };
    let result = if is_studio_command(&cli) {
        // Keep GUI event loops on the OS main thread as required by winit on macOS/Windows.
        open_pencil_cli::run_live(&cli).map_err(|err| err.to_string())
    } else if let Some(res) =
        run_with_large_stack(move || open_pencil_cli::run_live(&cli).map_err(|err| err.to_string()))
    {
        res
    } else {
        let _ = writeln!(std::io::stderr().lock(), "error: CLI execution panicked");
        return ExitCode::FAILURE;
    };

    match result {
        Ok(Some(output)) => {
            let mut stdout = std::io::stdout().lock();
            if writeln!(stdout, "{output}").is_err() {
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(err) => {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(stderr, "error: {err}");
            ExitCode::FAILURE
        }
    }
}
