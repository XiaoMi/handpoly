#[path = "../src/fixtures/download_fake_programmer.rs"]
mod download_fake_programmer;

fn main() -> std::io::Result<()> {
    download_fake_programmer::run()
}
