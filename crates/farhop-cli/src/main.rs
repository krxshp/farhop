//! Binary entry point for the Farhop inventory CLI.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = farhop_cli::run(
        &args,
        &mut std::io::stdin(),
        &mut std::io::stdout(),
        &mut std::io::stderr(),
        &|key| std::env::var(key).ok(),
    );
    std::process::exit(code);
}
