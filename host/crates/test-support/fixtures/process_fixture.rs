#[path = "../src/fixtures/process_fixture.rs"]
mod process_fixture;

fn main() -> std::io::Result<()> {
    process_fixture::run()
}
