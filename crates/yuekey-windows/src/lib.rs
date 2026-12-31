//! Windows setup, focus and dictation contracts. SPDX-License-Identifier: MIT
#[cfg(windows)]
pub mod app;
#[cfg(windows)]
pub mod native;
pub mod setup;
pub mod state;
pub mod weasel;
