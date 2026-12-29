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
use super::tab::TabId;
use super::tiles;
use crate::Instant;

/// How many messages are kept.
pub(super) const MAX_MESSAGES: usize = 50;
/// The window's width.
const LIST_WIDTH: f32 = 400.0;
/// The least height of the window's body (an empty list or one message).
const LIST_MIN_HEIGHT: f32 = 120.0;
/// The list's height when the window has room: it stays the same however many
/// notifications there are, so the footer stays where it is.
const LIST_HEIGHT: f32 = 240.0;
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
    /// Seen in the window (it was open and then closed) or marked read.
    pub(super) read: bool,
    /// Tells it apart from the others (for its own buttons).
    id: u64,
    at: Instant,
}

/// What a message's button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MessageAction {
    /// Shows the newer release found by the daily check (its notes and download).
    ShowUpdate,
    /// Reloads the page into the new build waiting in the browser (only made there).
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Reload,
    /// Opens the views and layouts on the song in this tab.
    ShowLayout(TabId),
    /// Quits and starts the downloaded update (only made on the desktop).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    RestartForUpdate,
}

impl MessageAction {
    fn label(self) -> &'static str {
        match self {
            Self::ShowUpdate | Self::ShowLayout(_) => "Show",
            Self::Reload => "Reload",
            Self::RestartForUpdate => "Restart now",
        }
    }
}

/// Work running in the background that the list shows above the messages while it lasts
/// (the update download, an audio export): a title, a line of progress, how far it is, and
/// a Cancel.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Activity {
    pub(super) title: String,
    pub(super) detail: String,
    /// Done so far (0..=1), when known; otherwise the bar moves without a measure.
    pub(super) fraction: Option<f32>,
    /// Cancel was clicked; the work is stopping.
    pub(super) cancelling: bool,
}

/// Which notifications the window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Filter {
    #[default]
    All,
    Unread,
}

/// The messages and whether their list is open.
#[derive(Debug, Default)]
pub(super) struct Inbox {
    messages: VecDeque<Message>,
    /// Whether the list is shown.
    pub(super) open: bool,
    /// Which messages the list shows.
    pub(super) filter: Filter,
    /// The bell's place, for the list to hang from (none: the window's top right corner).
    anchor: Option<Rect>,
    /// The last message's id.
    next_id: u64,
    /// Background work shown above the messages (and as a ring on the bell).
    pub(super) activity: Option<Activity>,
    /// The audio exports that are running, each with its id, shown the same way.
    pub(super) exports: Vec<(u64, Activity)>,
}

impl Inbox {
    /// Adds a message (the newest first, unread); an alert opens the list.
    pub(super) fn push(&mut self, text: String, alert: bool, action: Option<MessageAction>) {
        // The same message again (a retried action) is moved up, not repeated.
        self.messages.retain(|old| old.text != text);
        self.next_id = self.next_id.wrapping_add(1);
        self.messages.push_front(Message {
            text,
            alert,
            action,
            read: false,
            id: self.next_id,
            at: Instant::now(),
        });
        self.messages.truncate(MAX_MESSAGES);
        if alert {
            self.open = true;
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

    /// The messages the filter shows, newest first.
    fn shown(&self) -> impl Iterator<Item = &Message> {
        let unread_only = self.filter == Filter::Unread;
        self.messages
            .iter()
            .filter(move |message| !unread_only || !message.read)
    }

    /// How many are unread.
    pub(super) fn unread(&self) -> usize {
        self.messages.iter().filter(|message| !message.read).count()
    }

    /// Whether an unread one is an alert.
    fn unread_alert(&self) -> bool {
        self.messages
            .iter()
            .any(|message| !message.read && message.alert)
    }

    /// Closes the list: what it showed has been seen.
    pub(super) fn close(&mut self) {
        if self.open {
            for id in self.shown_ids() {
                self.set_read(id, true);
            }
        }
        self.open = false;
    }

    fn shown_ids(&self) -> Vec<u64> {
        self.shown().map(|message| message.id).collect()
    }

    fn set_read(&mut self, id: u64, read: bool) {
        if let Some(message) = self.messages.iter_mut().find(|message| message.id == id) {
            message.read = read;
        }
    }

    fn mark_all_read(&mut self) {
        for message in &mut self.messages {
            message.read = true;
        }
    }

    fn remove(&mut self, id: u64) {
        self.messages.retain(|message| message.id != id);
    }

    fn clear_read(&mut self) {
        self.messages.retain(|message| !message.read);
    }
}

/// What was clicked in the window.
enum Click {
    Close,
    Filter(Filter),
    Toggle(u64),
    Remove(u64),
    Action(u64, MessageAction),
    CancelActivity,
    CancelExport(u64),
    MarkAllRead,
    ClearRead,
    ClearAll,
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
    /// has none; the list then hangs from the window's corner). In the browser, a new build
    /// that is ready is offered here, with the window opened for it.
    pub(super) fn begin_messages(&mut self) {
        self.collect_notice();
        #[cfg(target_arch = "wasm32")]
        if crate::web::take_update_offer() {
            self.inform_with(
                "A new version of GuitarScore is ready. Reload to use it (a song with \
                 unsaved edits asks first).",
                MessageAction::Reload,
            );
            self.inbox.open = true;
        }
        self.inbox.anchor = None;
    }

    /// The bell in the toolbar: a dot with the count of new messages; a click opens or
    /// closes their list.
    pub(super) fn bell(&mut self, ui: &mut egui::Ui) {
        let unread = self.inbox.unread();
        let tip = "Notifications";
        let response = icons::toggle_button(ui, Icon::Bell, "Notifications", tip, self.inbox.open);
        if response.clicked() {
            if self.inbox.open {
                self.inbox.close();
            } else {
                self.inbox.open = true;
            }
        }
        self.inbox.anchor = Some(response.rect);
        let running = self.inbox.activity.as_ref().or(self
            .inbox
            .exports
            .first()
            .map(|(_, activity)| activity));
        if let Some(activity) = running {
            activity_ring(ui, response.rect, activity.fraction);
        }
        if unread > 0 {
            let tokens = style::tokens(ui);
            let alert = self.inbox.unread_alert();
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
    /// and close button, All/Unread tabs, the messages (each with its own clear button) and
    /// a footer to clear them. A click outside it (but not on the bell) or Escape closes
    /// it; what it showed then counts as read.
    pub(super) fn message_list(&mut self, ctx: &egui::Context) {
        // Never over the practice view (a message said this frame opened it): the message
        // waits for the full interface.
        if self.practice.shown {
            self.inbox.open = false;
        }
        if !self.inbox.open {
            return;
        }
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
        // The list's fixed height: what the window has room for under the bell (tabs, title
        // bar and footer take about 160 points), at most LIST_HEIGHT.
        let tallest = (screen.bottom() - top - 160.0).clamp(LIST_MIN_HEIGHT, LIST_HEIGHT);
        let mut click = None;
        let inbox = &self.inbox;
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
                            click = Some(Click::Close);
                        }
                        if let Some(chosen) = list_body(ui, inbox, tallest) {
                            click = Some(chosen);
                        }
                    });
            });
        let list = shown.response.rect;
        let (clicked_outside, escape) = ctx.input(|input| {
            let at = input.pointer.interact_pos();
            let outside = input.pointer.any_pressed()
                && at.is_some_and(|at| {
                    !list.contains(at) && !self.inbox.anchor.is_some_and(|bell| bell.contains(at))
                });
            (outside, input.key_pressed(egui::Key::Escape))
        });
        match click {
            Some(Click::Close) => self.inbox.close(),
            Some(Click::Filter(filter)) => self.inbox.filter = filter,
            Some(Click::Toggle(id)) => {
                let read = self
                    .inbox
                    .messages()
                    .find(|message| message.id == id)
                    .is_some_and(|message| message.read);
                self.inbox.set_read(id, !read);
            }
            Some(Click::Remove(id)) => self.inbox.remove(id),
            Some(Click::Action(id, action)) => {
                self.inbox.remove(id);
                self.inbox.close();
                match action {
                    MessageAction::ShowUpdate => self.show_waiting_update(),
                    MessageAction::ShowLayout(tab) => {
                        if let Some(index) = self.tab_index(tab) {
                            self.active = index;
                            self.open_score_views();
                        }
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    MessageAction::RestartForUpdate => self.restart_for_update(ctx),
                    #[cfg(target_arch = "wasm32")]
                    MessageAction::RestartForUpdate => {}
                    #[cfg(target_arch = "wasm32")]
                    MessageAction::Reload => crate::web::take_update(),
                    #[cfg(not(target_arch = "wasm32"))]
                    MessageAction::Reload => {}
                }
            }
            Some(Click::CancelActivity) => {
                #[cfg(not(target_arch = "wasm32"))]
                self.cancel_install();
            }
            Some(Click::CancelExport(id)) => self.tasks.cancel_audio_export(id),
            Some(Click::MarkAllRead) => self.inbox.mark_all_read(),
            Some(Click::ClearRead) => self.inbox.clear_read(),
            Some(Click::ClearAll) => self.inbox.messages.clear(),
            None => {}
        }
        if clicked_outside || escape {
            self.inbox.close();
        }
    }
}

/// Below the title bar: the All/Unread tabs, the messages and the footer.
fn list_body(ui: &mut egui::Ui, inbox: &Inbox, tallest: f32) -> Option<Click> {
    let mut click = None;
    let unread = inbox.unread();
    egui::Frame::new()
        .inner_margin(egui::Margin {
            left: 14,
            right: 14,
            top: 10,
            bottom: 4,
        })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let unread_tab = if unread > 0 {
                    format!("Unread ({unread})")
                } else {
                    "Unread".to_owned()
                };
                let chosen = usize::from(inbox.filter == Filter::Unread);
                if let Some(index) = tiles::segments_with_tips(
                    ui,
                    &[
                        ("All", "All notifications", "Every notification"),
                        (
                            &unread_tab,
                            "Unread notifications",
                            "Only the ones not seen yet",
                        ),
                    ],
                    chosen,
                ) {
                    click = Some(Click::Filter(if index == 1 {
                        Filter::Unread
                    } else {
                        Filter::All
                    }));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if unread > 0
                        && ui
                            .link("Mark all read")
                            .on_hover_text("Count every notification as seen")
                            .clicked()
                    {
                        click = Some(Click::MarkAllRead);
                    }
                });
            });
            ui.add_space(6.0);
            if let Some(activity) = &inbox.activity {
                if activity_row(ui, activity) {
                    click = Some(Click::CancelActivity);
                }
                ui.separator();
            }
            for (id, activity) in &inbox.exports {
                let cancelled = ui.push_id(id, |ui| activity_row(ui, activity)).inner;
                if cancelled {
                    click = Some(Click::CancelExport(*id));
                }
                ui.separator();
            }
            if inbox.shown().next().is_none() {
                let empty = if inbox.messages.is_empty() {
                    "No notifications"
                } else {
                    "No unread notifications"
                };
                let size = vec2(ui.available_width(), tallest);
                ui.allocate_ui_with_layout(
                    size,
                    Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        ui.set_min_size(size);
                        ui.label(RichText::new(empty).weak());
                    },
                );
                return;
            }
            // Always the same height (the footer stays put); inside a floating area the
            // scroll area would otherwise take only its least height.
            egui::ScrollArea::vertical()
                .max_height(tallest)
                .min_scrolled_height(tallest)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let now = Instant::now();
                    let mut first = true;
                    for message in inbox.shown() {
                        if !first {
                            ui.separator();
                        }
                        first = false;
                        if let Some(chosen) = message_row(ui, message, now) {
                            click = Some(chosen);
                        }
                    }
                });
        });
    // The footer is always there; its buttons are greyed out with nothing to clear.
    ui.add(egui::Separator::default().spacing(0.0));
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(14, 6))
        .show(ui, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(!inbox.messages.is_empty(), egui::Button::new("Clear all"))
                    .on_hover_text("Remove every notification")
                    .clicked()
                {
                    click = Some(Click::ClearAll);
                }
                let read = inbox.messages().any(|message| message.read);
                if ui
                    .add_enabled(read, egui::Button::new("Clear read"))
                    .on_hover_text("Remove the notifications already seen")
                    .clicked()
                {
                    click = Some(Click::ClearRead);
                }
            });
        });
    click
}

/// One message: a dot (red for an alert, hollow once read; a click on it marks the message
/// read or unread), its text (dimmed once read), how long ago it came, its action and a
/// button to remove it.
fn message_row(ui: &mut egui::Ui, message: &Message, now: Instant) -> Option<Click> {
    let mut click = None;
    let tokens = style::tokens(ui);
    let color = if message.alert {
        ui.visuals().error_fg_color
    } else {
        tokens.accent
    };
    ui.horizontal_top(|ui| {
        let (dot, response) = ui.allocate_exact_size(vec2(14.0, 18.0), Sense::click());
        let center = pos2(dot.center().x, dot.top() + 9.0);
        if message.read {
            ui.painter()
                .circle_stroke(center, 3.5, Stroke::new(1.2, tokens.text_weak));
        } else {
            ui.painter().circle_filled(center, 4.0, color);
        }
        if response.hovered() {
            ui.painter()
                .circle_stroke(center, 7.0, Stroke::new(1.0, tokens.line));
        }
        let tip = if message.read {
            "Mark as unread"
        } else {
            "Mark as read"
        };
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label(tip);
            node.set_role(egui::Role::Button);
        });
        if response.on_hover_text(tip).clicked() {
            click = Some(Click::Toggle(message.id));
        }
        let text_width = ui.available_width() - icons::BUTTON.x - 6.0;
        ui.vertical(|ui| {
            ui.set_width(text_width);
            let text = RichText::new(message.text.as_str());
            let text = if message.read {
                text.color(tokens.text_weak)
            } else {
                text.color(tokens.text)
            };
            ui.add(egui::Label::new(text).wrap());
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(ago(now.saturating_duration_since(message.at).as_secs()))
                        .small()
                        .weak(),
                );
                if let Some(action) = message.action
                    && ui.small_button(action.label()).clicked()
                {
                    click = Some(Click::Action(message.id, action));
                }
            });
        });
        if icons::button(
            ui,
            Icon::Delete,
            "Clear this notification",
            "Clear this notification",
        )
        .clicked()
        {
            click = Some(Click::Remove(message.id));
        }
    });
    click
}

/// The running work at the top of the list: its title, a progress bar, the line under
/// it and Cancel. Returns whether Cancel was clicked.
fn activity_row(ui: &mut egui::Ui, activity: &Activity) -> bool {
    let mut cancel = false;
    let tokens = style::tokens(ui);
    ui.vertical(|ui| {
        ui.label(RichText::new(activity.title.as_str()).color(tokens.text));
        ui.add_space(2.0);
        let bar = match activity.fraction {
            Some(fraction) => egui::ProgressBar::new(fraction.clamp(0.0, 1.0)),
            None => egui::ProgressBar::new(1.0).animate(true),
        };
        ui.add(bar.desired_height(6.0).fill(tokens.accent));
        ui.horizontal(|ui| {
            let detail = if activity.cancelling {
                "Cancelling…"
            } else {
                activity.detail.as_str()
            };
            ui.label(RichText::new(detail).small().weak());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(!activity.cancelling, egui::Button::new("Cancel").small())
                    .clicked()
                {
                    cancel = true;
                }
            });
        });
    });
    cancel
}

/// A thin ring around the bell's lower right corner showing how far running work is (a
/// turning arc when that is not known), so it is seen with the list closed too.
fn activity_ring(ui: &egui::Ui, bell: Rect, fraction: Option<f32>) {
    let tokens = style::tokens(ui);
    let center = bell.right_bottom() + vec2(-5.0, -5.0);
    let radius = 4.5;
    ui.painter()
        .circle_filled(center, radius + 1.5, ui.visuals().panel_fill);
    ui.painter()
        .circle_stroke(center, radius, Stroke::new(1.5, tokens.line));
    let (start, sweep) = match fraction {
        Some(fraction) => (0.0, fraction.clamp(0.0, 1.0) * std::f32::consts::TAU),
        None => {
            let turn = ui.input(|input| input.time) as f32 * 4.0;
            (turn, std::f32::consts::FRAC_PI_2 * 1.5)
        }
    };
    let steps = 24;
    let points: Vec<egui::Pos2> = (0..=steps)
        .map(|step| {
            let angle = start - std::f32::consts::FRAC_PI_2 + sweep * step as f32 / steps as f32;
            center + vec2(angle.cos(), angle.sin()) * radius
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(points, Stroke::new(1.5, tokens.accent)));
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(100));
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
        assert!(inbox.unread_alert());
        assert_eq!(
            inbox.latest().map(|m| m.text.as_str()),
            Some("Not saved: the disk is full")
        );
        // Closed, what it showed was seen.
        inbox.close();
        assert_eq!(inbox.unread(), 0);
        // The same message again moves up, unread, instead of repeating.
        inbox.push("37 bars placed".to_owned(), false, None);
        assert_eq!(inbox.messages().count(), 2);
        assert_eq!(inbox.unread(), 1);
        assert!(!inbox.unread_alert());
        for n in 0..(MAX_MESSAGES + 5) {
            inbox.push(format!("message {n}"), false, None);
        }
        assert_eq!(inbox.messages().count(), MAX_MESSAGES);
        assert_eq!(inbox.unread(), MAX_MESSAGES);
    }

    #[test]
    fn each_running_export_has_a_cancel_of_its_own() {
        use egui_kittest::kittest::Queryable as _;
        let export = |title: &str, cancelling| Activity {
            title: title.to_owned(),
            detail: "42 %".to_owned(),
            fraction: Some(0.42),
            cancelling,
        };
        let inbox = Inbox {
            exports: vec![
                (3, export("Exporting song.mp3", true)),
                (7, export("Exporting the stems of song", false)),
            ],
            ..Inbox::default()
        };
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(LIST_WIDTH, 320.0))
            .build_ui_state(
                |ui, clicked: &mut Option<u64>| {
                    if let Some(Click::CancelExport(id)) = list_body(ui, &inbox, LIST_MIN_HEIGHT) {
                        *clicked = Some(id);
                    }
                },
                None,
            );
        harness.run_steps(3);
        // The first is stopping already: its button is off.
        assert!(harness.query_by_label("Cancelling…").is_some());
        let buttons: Vec<_> = harness.get_all_by_label("Cancel").collect();
        assert_eq!(buttons.len(), 2);
        buttons[1].click();
        harness.run_steps(3);
        assert_eq!(*harness.state(), Some(7));
    }

    #[test]
    fn the_unread_filter_marks_and_clears_by_message() {
        let mut inbox = Inbox::default();
        for text in ["one", "two", "three"] {
            inbox.push(text.to_owned(), false, None);
        }
        let id = |inbox: &Inbox, text: &str| {
            inbox
                .messages()
                .find(|m| m.text == text)
                .map_or(0, |m| m.id)
        };
        inbox.set_read(id(&inbox, "two"), true);
        inbox.filter = Filter::Unread;
        let shown: Vec<_> = inbox.shown().map(|m| m.text.as_str()).collect();
        assert_eq!(shown, ["three", "one"]);
        // Closing marks what the filter showed.
        inbox.open = true;
        inbox.close();
        assert_eq!(inbox.unread(), 0);
        inbox.set_read(id(&inbox, "one"), false);
        let three = id(&inbox, "three");
        inbox.remove(three);
        inbox.clear_read();
        let left: Vec<_> = inbox.messages().map(|m| m.text.as_str()).collect();
        assert_eq!(left, ["one"]);
        inbox.mark_all_read();
        assert_eq!(inbox.unread(), 0);
    }

    #[test]
    fn ages_read_like_a_person_says_them() {
        assert_eq!(ago(5), "just now");
        assert_eq!(ago(125), "2 min ago");
        assert_eq!(ago(7_300), "2 h ago");
    }
}
