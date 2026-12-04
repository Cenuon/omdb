fn main() {
    if let Err(error) = omdb_plugin_cli::run_cli(std::env::args().skip(1)) {
        omdb_plugin_cli::print_error(&error);
        std::process::exit(1);
    }
}
