use zentra::error::ZentraResult;

fn main() {
    if let Err(error) = run() {
        eprintln!("Zentra: {error}");
        std::process::exit(1);
    }
}

fn run() -> ZentraResult<()> {
    #[cfg(windows)]
    {
        zentra::app::run()
    }

    #[cfg(not(windows))]
    {
        println!("Zentra currently targets Windows 10 and later.");
        Ok(())
    }
}
