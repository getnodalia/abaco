// SPDX-License-Identifier: MIT OR Apache-2.0
//! In-app updates: one quiet check a while after startup, "Check for updates…" in the menu, and
//! the windows that offer the new release and install it. The flow and the windows are
//! `nodalia-update`'s, shared with the other Nodalia apps; it reads Ábaco's own release pages (not
//! the rate-limited GitHub API), verifies the download against the digest GitHub publishes, and
//! replaces an AppImage or `Abaco.app` in place. Other installs get the release page instead.

use abaco_app::i18n::{self, Lang};
use abaco_app::UPDATE_APP;
use nodalia_update::egui::{Action, Style, Updater};

/// What the update check and its windows are doing between frames.
pub struct Updates {
    updater: Updater,
    /// "Check for updates…" was chosen; the next frame starts it with the context.
    check_requested: bool,
}

impl Updates {
    pub fn new() -> Self {
        Self {
            updater: Updater::new(UPDATE_APP)
                .with_accent([0xa2, 0x3b, 0x72])
                .with_style(Style::Engineering),
            check_requested: false,
        }
    }

    pub fn check_now(&mut self) {
        self.check_requested = true;
    }

    /// A window of the updater is open: it is modal, so keys must not reach the document.
    pub fn is_open(&self) -> bool {
        self.updater.is_open()
    }

    /// Starts the checks, draws the windows and reports what they ask for. `safe_to_close` is
    /// whether the app can exit without losing work: an install waits until it is. `at_start` is
    /// whether the person wants the quiet check.
    pub fn frame(&mut self, ctx: &egui::Context, safe_to_close: bool, at_start: bool) {
        if std::mem::take(&mut self.check_requested) {
            self.updater.check_now(ctx);
        } else if at_start {
            self.updater.check_at_start(ctx);
        }
        let language = match i18n::current() {
            Lang::Es => nodalia_update::Language::Spanish,
            Lang::En => nodalia_update::Language::English,
        };
        let poll = self.updater.poll();
        let shown = self.updater.show(ctx, language, safe_to_close);
        for action in [poll, shown] {
            act(ctx, action);
        }
    }
}

fn act(ctx: &egui::Context, action: Action) {
    match action {
        Action::OpenUrl(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
        Action::Exit => {
            // The new version is starting, or a helper waits for this process to end. The install
            // only ran once nothing was unsaved, so the close goes through; exit anyway if the
            // window has not closed soon.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(5));
                std::process::exit(0);
            });
        }
        Action::None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_at_start_is_silent_until_it_finds_something() {
        let mut updates = Updates::new();
        assert!(!updates.is_open());
        updates
            .updater
            .set_status(nodalia_update::egui::Status::Checking { user: false });
        assert!(!updates.is_open());
        updates
            .updater
            .set_status(nodalia_update::egui::Status::Checking { user: true });
        assert!(updates.is_open());
    }
}
