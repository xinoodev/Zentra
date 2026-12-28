#[cfg(windows)]
pub mod windows_app;

#[cfg(windows)]
pub use windows_app::run;
