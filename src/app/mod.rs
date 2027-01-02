// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

//! What `App` does, by topic. `App` itself is in `main.rs`, so that the features next to that can use it, too.

mod archive;
mod closing;
mod command_bar;
mod commands;
mod events;
mod folders;
mod layout;
mod linked;
mod looks;
mod menus;
mod order;
mod pages;
mod panels;
mod picker;
mod saving;
mod selection;
mod sleep;
mod spaces;
mod splits;
mod tabs;
mod updates;
mod windows;

pub use looks::{Look, OfferIcons};
pub use picker::{Picker, Purpose};
pub use saving::Membership;
pub use updates::SETTINGS_CHECK;
pub use windows::Moving;
