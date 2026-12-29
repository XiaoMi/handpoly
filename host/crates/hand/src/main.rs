//! The `hand` command line: a thin client for the resident daemon.

fn main() {
    std::process::exit(hand::cli::run());
}
