fn main() {
    if let Err(error) = luma_automation::run_mcp() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
