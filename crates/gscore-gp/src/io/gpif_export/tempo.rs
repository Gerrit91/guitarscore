//! The master track's `Tempo` automations.

use super::cdata;
use crate::io::gpif_import::tempo::mid_bar_tempos;
use crate::model::{Song, TempoMark};

/// One `Tempo` automation.
struct TempoAutomation<'a> {
    bar: i64,
    position: f64,
    /// Quarter notes per minute.
    tempo: i32,
    /// How it is written, while it says that tempo.
    mark: TempoMark,
    /// Moves gradually to the next one.
    gradual: bool,
    hidden: bool,
    name: &'a str,
}

impl TempoAutomation<'_> {
    fn write(&self, xml: &mut String) {
        let name = if self.name.is_empty() {
            String::new()
        } else {
            format!("<Text>{}</Text>", cdata(self.name))
        };
        let value = match self.mark.saying(self.tempo) {
            Some(mark) => format!("{} {}", mark.count(), mark.unit),
            None => format!("{} 2", self.tempo),
        };
        xml.push_str(&format!(
            "<Automation><Type>Tempo</Type><Linear>{}</Linear><Bar>{}</Bar><Position>{}</Position><Visible>{}</Visible>{name}<Value>{value}</Value></Automation>",
            self.gradual, self.bar, self.position, !self.hidden
        ));
    }
}

/// A position as the file had it: a short number, not the nearest `f32` in full.
fn exact(position: f32) -> f64 {
    position.to_string().parse().unwrap_or(0.0)
}

impl Song {
    /// Writes every tempo of the song (GuitarScore: Guitar Pro 6 and later keep them all
    /// here; the model has them on the bars and beats).
    pub(super) fn write_tempo_automations(&self, xml: &mut String) {
        let bar_at = |bar: usize| i64::try_from(bar).unwrap_or(i64::MAX);
        for (index, header) in self.measure_headers.iter().enumerate() {
            let start = TempoAutomation {
                bar: bar_at(index),
                position: 0.0,
                tempo: header.tempo,
                mark: header.tempo_mark,
                gradual: header.gradual_tempo,
                hidden: header.hide_tempo,
                name: &header.tempo_name,
            };
            // The first bar always has one: the song's, unless the file gave the bar its own
            // (a `Tempo` automation at position 0 that differs from the song header).
            if index == 0 {
                TempoAutomation {
                    tempo: if header.tempo > 0 {
                        header.tempo
                    } else {
                        i32::from(self.tempo)
                    },
                    hidden: self.hide_tempo,
                    name: self.gpif_tempo_text.as_deref().unwrap_or_default(),
                    ..start
                }
                .write(xml);
            } else if header.tempo > 0 {
                start.write(xml);
            }
        }
        // A tempo change at the bar's very end, as the file had it (the next bar's tempo is
        // what is heard; when it becomes the next bar's tempo, that one is already written).
        for (index, header) in self.measure_headers.iter().enumerate() {
            let next = self.measure_headers.get(index.saturating_add(1));
            let next_tempo = next.map_or(0, |header| header.tempo);
            for &(position, tempo) in &header.end_tempos {
                if position >= 1.0 && i32::from(tempo) == next_tempo {
                    continue;
                }
                TempoAutomation {
                    bar: bar_at(index),
                    position: exact(position),
                    tempo: i32::from(tempo),
                    mark: TempoMark::default(),
                    gradual: false,
                    hidden: false,
                    name: "",
                }
                .write(xml);
            }
            // Those inside a bar where no beat starts.
            for &(position, tempo, gradual) in &header.mid_tempos {
                let (mark, hidden, name) = header.mid_sign(position);
                TempoAutomation {
                    bar: bar_at(index),
                    position: exact(position),
                    tempo: i32::from(tempo),
                    mark,
                    gradual,
                    hidden,
                    name,
                }
                .write(xml);
            }
        }
        // Tempo automations a damaged file pointed past the last bar, kept as written.
        for &(bar, position, tempo) in &self.orphan_tempos {
            TempoAutomation {
                bar: i64::from(bar),
                position: exact(position),
                tempo: i32::from(tempo),
                mark: TempoMark::default(),
                gradual: false,
                hidden: true,
                name: "",
            }
            .write(xml);
        }
        // Those on a beat, which the kept ones do not already hold.
        for change in mid_bar_tempos(self) {
            let kept = self.measure_headers.get(change.bar);
            let known = kept.is_some_and(|header| {
                let mut kept = header.mid_tempos.iter();
                kept.any(|&(other, tempo, _)| {
                    let same = i32::from(tempo) == i32::from(change.tempo);
                    same && (f64::from(other) - change.position).abs() < 1e-4
                })
            });
            if !known {
                TempoAutomation {
                    bar: bar_at(change.bar),
                    position: change.position,
                    tempo: i32::from(change.tempo),
                    mark: change.mark,
                    gradual: change.gradual,
                    hidden: change.hidden,
                    name: &change.name,
                }
                .write(xml);
            }
        }
    }
}
