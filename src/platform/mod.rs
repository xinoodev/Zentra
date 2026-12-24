#[cfg(windows)]
pub mod windows;

#[cfg(not(windows))]
pub mod windows {
    // Platform boundary placeholder for non-Windows tooling and tests.
}
