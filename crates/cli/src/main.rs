use detect::HostSystem;
use std::io::{stderr, stdin, stdout, IsTerminal};

fn main() {
    // The only place a real write backend is created.
    let mut backend = match adapters::apply::host_backend() {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    };
    let interactive = stdin().is_terminal();
    let code = browser_forge_cli::run_with(
        std::env::args_os(),
        &HostSystem,
        backend.as_mut(),
        &mut stdin().lock(),
        interactive,
        &mut stdout().lock(),
        &mut stderr().lock(),
    );
    std::process::exit(code);
}
