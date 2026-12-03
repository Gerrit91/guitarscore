//! The messages behind the toolbar's bell: what the app has to say (an error, a warning, a
//! result), kept in a list instead of a bar over the score that fades away.
//!
//! A message is an alert (something failed or needs a look: the list opens by itself) or
//! information (the bell only shows that there is something new). Every `self.notice` set
//! anywhere in the app comes in as an alert at the next frame; [`GuitarScoreApp::inform`]
//! adds information. The newest come first; the list keeps [`MAX_MESSAGES`].

use std::collections::VecDeque;

use egui::{Align, Color32, Layout, Rect, RichText, Sense, Stroke, pos2, vec2};

use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::style;
use crate::Instant;

/// How many messages are kept.
pub(super) const MAX_MESSAGES: usize = 50;
/// The window's width.
const LIST_WIDTH: f32 = 400.0;
/// The least height of the window's body (an empty list or one message).
const LIST_MIN_HEIGHT: f32 = 120.0;
/// The window's title.
const TITLE: &str = "Notifications";
/// The list's id (an egui area).
const LIST_ID: &str = "gscore_messages";

/// One message.
#[derive(Debug, Clone)]
pub(super) struct Message {
    pub(super) text: String,
    /// Something failed or needs a look (the list opened for it).
    pub(super) alert: bool,
    /// What its button does, if it has one.
    pub(super) action: Option<MessageAction>,
    at: Instant,
}

/// What a message's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MessageAction {
    /// Shows the newer release found by the daily check (its notes and download).
    ShowUpdate,
}

impl MessageAction {
    fn label(self) -> &'static str {
        match self {
            Self::ShowUpdate => "Show",
        }
    }
}

/// The messages and whether their list is open.
#[derive(Debug, Default)]
pub(super) struct Inbox {
    messages: VecDeque<Message>,
    /// How many came since the list was last seen.
    unread: usize,
    /// Whether the list is shown.
    pub(super) open: bool,
    /// The bell's place, for the list to hang from (none: the window's top right corner).
    anchor: Option<Rect>,
}

impl Inbox {
    /// Adds a message (the newest first); an alert opens the list.
    pub(super) fn push(&mut self, text: String, alert: bool, action: Option<MessageAction>) {
        // The same message again (a retried action) is moved up, not repeated.
        self.messages.retain(|old| old.text != text);
        self.messages.push_front(Message {
            text,
            alert,
            action,
            at: Instant::now(),
        });
        self.messages.truncate(MAX_MESSAGES);
        // A message that comes while the list is open (or opens it) is seen at once.
        if alert {
            self.open = true;
        }
        if !self.open {
            self.unread = self.unread.saturating_add(1).min(self.messages.len());
        }
    }

    /// The newest message, if there is one.
    pub(super) fn latest(&self) -> Option<&Message> {
        self.messages.front()
    }

    /// The messages, newest first.
    pub(super) fn messages(&self) -> impl Iterator<Item = &Message> {
        self.messages.iter()
    }

    /// How many came since the list was last seen.
    pub(super) fn unread(&self) -> usize {
        self.unread
    }
}

impl GuitarScoreApp {
    /// Adds `text` as information: the bell shows it is there; the list does not open.
    pub(super) fn inform(&mut self, text: impl Into<String>) {
        self.inbox.push(text.into(), false, None);
    }

    /// Adds `text` as information with a button doing `action`.
    pub(super) fn inform_with(&mut self, text: impl Into<String>, action: MessageAction) {
        self.inbox.push(text.into(), false, Some(action));
    }

    /// Takes a notice set since the last look into the messages, as an alert.
    pub(super) fn collect_notice(&mut self) {
        if let Some(text) = self.notice.take() {
            self.inbox.push(text, true, None);
        }
    }

    /// At a frame's start: the bell places itself again if it is drawn (the practice view
    /// has none; the list then hangs from the window's corner).
    pub(super) fn begin_messages(&mut self) {
        self.collect_notice();
        self.inbox.anchor = None;
    }

    /// The bell in the toolbar: a dot with the count of new messages; a click opens or
    /// closes their list.
    pub(super) fn bell(&mut self, ui: &mut egui::Ui) {
        let unread = self.inbox.unread();
        let tip = match unread {
            0 if self.inbox.messages.is_empty() => "Notifications: none yet".to_owned(),
            0 => "Notifications".to_owned(),
            1 => "Notifications: 1 new".to_owned(),
            n => format!("Notifications: {n} new"),
        };
        let response = icons::toggle_button(ui, Icon::Bell, "Notifications", &tip, self.inbox.open);
        if response.clicked() {
            self.inbox.open = !self.inbox.open;
        }
        self.inbox.anchor = Some(response.rect);
        if unread > 0 {
            let tokens = style::tokens(ui);
            let alert = self
                .inbox
                .messages()
                .take(unread)
                .any(|message| message.alert);
            let fill = if alert {
                ui.visuals().error_fg_color
            } else {
                tokens.accent
            };
            let text = if unread > 9 {
                "9+".to_owned()
            } else {
                unread.to_string()
            };
            let center = response.rect.right_top() + vec2(-5.0, 5.0);
            let radius = if text.len() > 1 { 7.0 } else { 6.0 };
            ui.painter().circle(
                center,
                radius,
                fill,
                Stroke::new(1.5, ui.visuals().panel_fill),
            );
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(9.0),
                Color32::WHITE,
            );
        }
    }

    /// The notifications window under the bell, while it is open: the shared title bar
    /// and close button, the messages and a footer to clear them. A click outside it (but
    /// not on the bell) or Escape closes it; seeing it marks the messages read.
    pub(super) fn message_list(&mut self, ctx: &egui::Context) {
        if !self.inbox.open {
            return;
        }
        self.inbox.unread = 0;
        let screen = ctx.content_rect();
        let right = self
            .inbox
            .anchor
            .map_or(screen.right() - 8.0, |bell| bell.right());
        let top = self
            .inbox
            .anchor
            .map_or(screen.top() + 8.0, |bell| bell.bottom() + 6.0);
        let left = (right - LIST_WIDTH).max(screen.left() + 8.0);
        let tallest = (screen.bottom() - top - 120.0).clamp(LIST_MIN_HEIGHT, 520.0);
        let mut clear = false;
        let mut close = false;
        let mut chosen = None;
        let shown = egui::Area::new(egui::Id::unique(LIST_ID))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(left, top))
            .show(ctx, |ui| {
                style::window_frame(ui.ctx())
                    .corner_radius(6)
                    .shadow(ui.visuals().popup_shadow)
                    .show(ui, |ui| {
                        ui.set_width(LIST_WIDTH);
                        if style::window_title_bar(ui, TITLE, &mut None) {
                            close = true;
                        }
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.set_min_height(LIST_MIN_HEIGHT);
                                if self.inbox.messages.is_empty() {
                                    ui.centered_and_justified(|ui| {
                                        ui.label(RichText::new("No notifications").weak());
                                    });
                                    return;
                                }
                                // Inside a floating area the scroll area would take only its
                                // least height; it gets its full height once it scrolls.
                                egui::ScrollArea::vertical()
                                    .max_height(tallest)
                                    .min_scrolled_height(tallest)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        let now = Instant::now();
                                        let count = self.inbox.messages.len();
                                        for (index, message) in self.inbox.messages().enumerate() {
                                            if let Some(action) = message_row(ui, message, now) {
                                                chosen = Some(action);
                                            }
                                            if index + 1 < count {
                                                ui.separator();
                                            }
                                        }
                                    });
                            });
                        if !self.inbox.messages.is_empty() {
                            ui.add(egui::Separator::default().spacing(0.0));
                            egui::Frame::new()
                                .inner_margin(egui::Margin::symmetric(14, 6))
                                .show(ui, |ui| {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .button("Clear all")
                                            .on_hover_text("Forget every notification")
                                            .clicked()
                                        {
                                            clear = true;
                                        }
                                    });
                                });
                        }
                    });
            });
        if clear {
            self.inbox.messages.clear();
        }
        if let Some(action) = chosen {
            self.inbox
                .messages
                .retain(|message| message.action != Some(action));
            close = true;
            match action {
                MessageAction::ShowUpdate => self.show_waiting_update(),
            }
        }
        let list = shown.response.rect;
        let (clicked_outside, escape) = ctx.input(|input| {
            let at = input.pointer.interact_pos();
            let outside = input.pointer.any_pressed()
                && at.is_some_and(|at| {
                    !list.contains(at) && !self.inbox.anchor.is_some_and(|bell| bell.contains(at))
                });
            (outside, input.key_pressed(egui::Key::Escape))
        });
        if close || clicked_outside || escape {
            self.inbox.open = false;
        }
    }
}

/// One message: a dot (red for an alert), its text, how long ago it came and its button.
/// Returns the button's action when it is clicked.
fn message_row(ui: &mut egui::Ui, message: &Message, now: Instant) -> Option<MessageAction> {
    let mut chosen = None;
    let tokens = style::tokens(ui);
    let color = if message.alert {
        ui.visuals().error_fg_color
    } else {
        tokens.accent
    };
    ui.horizontal_top(|ui| {
        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
        ui.painter()
            .circle_filled(pos2(dot.center().x, dot.top() + 8.0), 3.5, color);
        ui.vertical(|ui| {
            ui.add(egui::Label::new(message.text.as_str()).wrap());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(ago(now.saturating_duration_since(message.at).as_secs()))
                        .small()
                        .weak(),
                );
                if let Some(action) = message.action
                    && ui.small_button(action.label()).clicked()
                {
                    chosen = Some(action);
                }
            });
        });
    });
    chosen
}

/// "just now", "5 min ago", "2 h ago".
fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "just now".to_owned(),
        60..3_600 => format!("{} min ago", seconds / 60),
        _ => format!("{} h ago", seconds / 3_600),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alert_opens_the_list_and_information_only_counts() {
        let mut inbox = Inbox::default();
        inbox.push("37 bars placed".to_owned(), false, None);
        assert!(!inbox.open);
        assert_eq!(inbox.unread(), 1);
        inbox.push("Not saved: the disk is full".to_owned(), true, None);
        assert!(inbox.open);
        assert_eq!(inbox.unread(), 1, "the alert is seen in the list it opened");
        inbox.open = false;
        assert_eq!(
            inbox.latest().map(|m| m.text.as_str()),
            Some("Not saved: the disk is full")
        );
        // The same message again moves up instead of repeating.
        inbox.push("37 bars placed".to_owned(), false, None);
        assert_eq!(inbox.messages().count(), 2);
        assert_eq!(inbox.latest().map(|m| m.alert), Some(false));
        for n in 0..(MAX_MESSAGES + 5) {
            inbox.push(format!("message {n}"), false, None);
        }
        assert_eq!(inbox.messages().count(), MAX_MESSAGES);
        assert_eq!(inbox.unread(), MAX_MESSAGES);
    }

    #[test]
    fn ages_read_like_a_person_says_them() {
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(125), "2 min ago");
        assert_eq!(ago(7_300), "2 h ago");
    }
}
