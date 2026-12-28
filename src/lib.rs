//! Zentra's reusable core and platform integration modules.
//!
//! The background executable and optional UI share this library so the
//! implemented geometry, configuration, layout, and Win32 APIs remain part of
//! the public crate instead of being compiled as unused binary-local modules.

pub mod app;
pub mod config;
pub mod error;
pub mod geometry;
pub mod platform;
pub mod zones;
