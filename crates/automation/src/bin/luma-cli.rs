fn main() {
    if let Err(error) = luma_automation::run_cli() {
        eprintln!("{}", serde_json::json!({"error":error}));
        std::process::exit(1);
    }
}
