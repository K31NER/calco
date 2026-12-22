#![windows_subsystem = "windows"]

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--muestra") {
        return calco_app::muestra::correr(&args[1..]);
    }
    Ok(())
}
