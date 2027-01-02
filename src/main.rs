use zentra::{config::Settings, error::ZentraResult};

fn main() {
    if let Err(error) = run() {
        eprintln!("Zentra: {error}");
        std::process::exit(1);
    }
}

fn run() -> ZentraResult<()> {
    #[cfg(windows)]
    {
        let (settings, notices) = Settings::load()?;
        let config_path = Settings::path()?.display().to_string();
        zentra::input::windows::start(settings.clone());
        zentra::ui::windows_ui::run(settings, config_path, notices);
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = Settings::default();
        println!("Zentra currently targets Windows 10 and later.");
        Ok(())
    }
}
