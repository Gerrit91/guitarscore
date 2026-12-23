//! Per-band peak hold for one sound-chain window, entirely on the UI thread.

use gscore_audio::{SPECTRUM_BANDS, SPECTRUM_FLOOR_DB, SPECTRUM_TOP_DB};

const HOLD_SECONDS: f64 = 1.5;
const FALL_DB_PER_SECOND: f32 = 24.0;
type Bands = [f32; SPECTRUM_BANDS];
type Source = (usize, Option<usize>, usize);

#[derive(Debug)]
pub(super) struct Spectrum {
    pub(super) live: Bands,
    pub(super) peaks: Bands,
    until: [f64; SPECTRUM_BANDS],
    last: f64,
    source: Option<Source>,
}

impl Default for Spectrum {
    fn default() -> Self {
        Self {
            live: [SPECTRUM_FLOOR_DB; SPECTRUM_BANDS],
            peaks: [SPECTRUM_FLOOR_DB; SPECTRUM_BANDS],
            until: [0.0; SPECTRUM_BANDS],
            last: 0.0,
            source: None,
        }
    }
}

impl Spectrum {
    /// Return whether the plot needs another repaint even if playback has stopped.
    pub(super) fn update(&mut self, source: Option<Source>, bands: Bands, now: f64) -> bool {
        if self.source != source || now < self.last {
            *self = Self::default();
            self.source = source;
        }
        if source.is_none() {
            return false;
        }
        self.live = bands.map(|db| {
            if db.is_finite() {
                db.clamp(SPECTRUM_FLOOR_DB, SPECTRUM_TOP_DB)
            } else {
                SPECTRUM_FLOOR_DB
            }
        });
        let mut falling = false;
        for ((peak, until), &db) in self.peaks.iter_mut().zip(&mut self.until).zip(&self.live) {
            // Only charge the part of this frame after the hold expired.
            let elapsed = (now - self.last.max(*until)).max(0.0) as f32;
            *peak -= elapsed * FALL_DB_PER_SECOND;
            if db >= *peak {
                *peak = db;
                *until = now + HOLD_SECONDS;
            } else {
                falling = true;
            }
        }
        self.last = now;
        falling
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_hold_independently_then_fall_across_a_partial_frame() {
        let mut plot = Spectrum::default();
        let source = Some((1, None, 2));
        let mut bands = [-60.0; SPECTRUM_BANDS];
        bands[0] = -12.0;
        plot.update(source, bands, 0.0);
        bands.swap(0, 1);
        assert!(plot.update(source, bands, 1.0));
        bands[1] = -60.0;
        assert!(plot.update(source, bands, 1.75));
        assert_eq!(plot.peaks[0], -18.0);
        assert_eq!(plot.peaks[1], -12.0);
        assert!(!plot.update(source, bands, 6.0));
        assert_eq!(plot.peaks, bands);
    }

    #[test]
    fn changing_the_probe_clears_the_previous_track_or_block() {
        let mut plot = Spectrum::default();
        plot.update(Some((1, None, 2)), [-10.0; SPECTRUM_BANDS], 1.0);
        assert!(!plot.update(Some((1, None, 3)), [f32::NAN; SPECTRUM_BANDS], 1.1));
        assert_eq!(plot.peaks, [SPECTRUM_FLOOR_DB; SPECTRUM_BANDS]);
    }
}
