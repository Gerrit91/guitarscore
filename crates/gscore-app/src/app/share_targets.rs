//! The messengers and services a share link is sent through, and whether the link fits in
//! one of their messages. A link over a message's character limit is cut there, so the
//! Share Link window shows a mark per place instead of leaving it to the recipient.
//!
//! The figures are the messages' character limits (2026). Clients also wrap or shorten
//! long links below some of them, which the tooltips say where it matters.

use egui::{Color32, RichText, vec2};

/// The color of a place the link fits in.
pub(super) const FITS: Color32 = Color32::from_rgb(0x3f, 0x9a, 0x55);

/// A place people send links to, and the most characters one message of it holds.
pub(super) struct Messenger {
    /// The name shown.
    pub(super) name: &'static str,
    /// The most characters a message may have.
    pub(super) limit: usize,
    /// What the limit is, for the tooltip ("a message", "a direct message").
    pub(super) what: &'static str,
    /// What else to know (some clients wrap long links below the limit).
    pub(super) note: &'static str,
}

/// The messengers and services, the shortest limit first.
pub(super) const MESSENGERS: &[Messenger] = &[
    Messenger {
        name: "Instagram",
        limit: 1_000,
        what: "a direct message",
        note: "",
    },
    Messenger {
        name: "SMS",
        limit: 1_600,
        what: "a text message",
        note: "sent as several parts",
    },
    Messenger {
        name: "Discord",
        limit: 2_000,
        what: "a message",
        note: "",
    },
    Messenger {
        name: "Slack",
        limit: 4_000,
        what: "a message",
        note: "",
    },
    Messenger {
        name: "Telegram",
        limit: 4_096,
        what: "a message",
        note: "",
    },
    Messenger {
        name: "Email",
        limit: 32_000,
        what: "a mail body",
        note: "some clients wrap long lines",
    },
    Messenger {
        name: "WhatsApp",
        limit: 65_536,
        what: "a message",
        note: "",
    },
];

/// Whether a link of `characters` fits in `messenger`'s message.
pub(super) fn fits(messenger: &Messenger, characters: usize) -> bool {
    characters <= messenger.limit
}

/// `value` with spaces between thousands, for the limits (65536 -> "65 536").
pub(super) fn thousands(value: usize) -> String {
    let text = value.to_string();
    let length = text.len();
    let mut out = String::with_capacity(length.saturating_add(length / 3));
    for (index, digit) in text.chars().enumerate() {
        let left = length.saturating_sub(index);
        if index > 0 && left % 3 == 0 {
            out.push(' ');
        }
        out.push(digit);
    }
    out
}

/// One mark per messenger: a green tick where the link fits in one message, a weak cross
/// where it is cut, with the limit in the tooltip. The marks are painted: the text font
/// has no tick or cross.
pub(super) fn marks(ui: &mut egui::Ui, characters: usize) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for messenger in MESSENGERS {
            let fits = fits(messenger, characters);
            let color = if fits {
                FITS
            } else {
                ui.visuals().weak_text_color()
            };
            let mut note = format!(
                "{}: up to {} characters in {}",
                messenger.name,
                thousands(messenger.limit),
                messenger.what
            );
            if !messenger.note.is_empty() {
                note.push_str(&format!(" ({})", messenger.note));
            }
            note.push_str(&format!(
                "; this link has {}, so it {}",
                thousands(characters),
                if fits { "fits" } else { "is cut" }
            ));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let side = 11.0;
                let (rect, _) = ui.allocate_exact_size(vec2(side, side), egui::Sense::hover());
                paint_mark(ui.painter(), rect, fits, color);
                ui.label(RichText::new(messenger.name).small().color(color));
            })
            .response
            .on_hover_text(note);
        }
    });
}

/// A tick (fits) or a cross (is cut) in `rect`.
fn paint_mark(painter: &egui::Painter, rect: egui::Rect, fits: bool, color: Color32) {
    let stroke = egui::Stroke::new(1.6, color);
    let at = |x: f32, y: f32| {
        egui::pos2(
            rect.left() + rect.width() * x,
            rect.top() + rect.height() * y,
        )
    };
    if fits {
        painter.line_segment([at(0.1, 0.55), at(0.4, 0.85)], stroke);
        painter.line_segment([at(0.4, 0.85), at(0.92, 0.18)], stroke);
    } else {
        painter.line_segment([at(0.2, 0.2), at(0.8, 0.8)], stroke);
        painter.line_segment([at(0.8, 0.2), at(0.2, 0.8)], stroke);
    }
}

/// A link's length for people: "980 bytes", "24.4 KB", "1.2 MB" (a link's characters are
/// its bytes; 1 KB is 1 000).
pub(super) fn human_size(characters: usize) -> String {
    let value = characters as f64;
    if characters < 1_000 {
        format!("{characters} bytes")
    } else if characters < 1_000_000 {
        format!("{:.1} KB", value / 1_000.0)
    } else {
        format!("{:.1} MB", value / 1_000_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_reads_in_bytes_kilobytes_or_megabytes() {
        assert_eq!(human_size(980), "980 bytes");
        assert_eq!(human_size(24_980), "25.0 KB");
        assert_eq!(human_size(4_430), "4.4 KB");
        assert_eq!(human_size(1_200_000), "1.2 MB");
    }

    #[test]
    fn the_limits_rise_from_the_shortest_message_to_the_longest() {
        let mut previous = 0_usize;
        for messenger in MESSENGERS {
            assert!(
                messenger.limit > previous,
                "{} is out of order",
                messenger.name
            );
            assert!(!messenger.what.is_empty(), "{}", messenger.name);
            previous = messenger.limit;
        }
        assert_eq!(
            MESSENGERS.last().map(|messenger| messenger.name),
            Some("WhatsApp")
        );
    }

    #[test]
    fn a_link_fits_a_message_up_to_its_limit() {
        let discord = MESSENGERS
            .iter()
            .find(|messenger| messenger.name == "Discord")
            .expect("Discord is listed");
        assert!(fits(discord, 1));
        assert!(fits(discord, discord.limit));
        assert!(!fits(discord, discord.limit.saturating_add(1)));
    }

    #[test]
    fn thousands_are_grouped() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000), "1 000");
        assert_eq!(thousands(65_536), "65 536");
        assert_eq!(thousands(1_234_567), "1 234 567");
    }
}
