//! One pass over a song spread over several cores, for offline renders.
//!
//! Every engine follows the whole song (its events, faders and the choice of plucks), which
//! costs little; the strings, SoundFont voices and chains, which cost nearly everything, are
//! computed only for the engine's own share of the tracks. One more engine adds the strips
//! up in their order and runs what comes after them (the buses, the loudness gain, the
//! master, the click and the limiter). The samples are exactly those of one engine.
//!
//! Tracks with plugins are not spread: the mixer lines the strips up by each plugin's
//! latency, which only the engine running the plugin knows.

use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel};

use gscore_play::PlayError;

use super::{Sources, SynthEngine};
use crate::cores::Turn;
use crate::mixer::StripSound;

/// The blocks an engine hands over at once: about a tenth of a second of sound, so handing
/// over costs nothing beside computing them.
const BLOCKS: usize = 64;
/// How many such pieces (4 MB for each strip, 3 s of sound) an engine may be ahead of the one
/// adding them up. Different tracks are busy at different times: with little room everybody
/// waits for whoever is busiest at the moment (4 pieces took a fifth longer, 250 no less).
const AHEAD: usize = 32;
/// One share of the engines playing SoundFont tracks for this many cores: each renders all
/// the SoundFont's voices (they compete for places across tracks), so few cores had better
/// not repeat that.
const CORES_PER_SOUNDFONT_SHARE: usize = 4;

/// [`BLOCKS`] blocks (fewer at the end) of a share's strips, block after block.
type Piece = Vec<StripSound>;

/// Takes the next block of a mix (which one, by its place), left and right.
pub(crate) type TakeBlock<'a> = &'a mut dyn FnMut(usize, &[f32], &[f32]) -> Result<(), PlayError>;

impl SynthEngine {
    /// The strips (their places in the sequence) each engine takes, for `cores` cores.
    fn shares(&self, cores: usize) -> Vec<Vec<usize>> {
        let mut shares = Vec::new();
        let mut soundfont = Vec::new();
        for (position, drums) in self.mixer.strip_drums().enumerate() {
            if self.needs_soundfont(position, drums) {
                soundfont.push(position);
            } else {
                shares.push(vec![position]);
            }
        }
        let count = (cores / CORES_PER_SOUNDFONT_SHARE).clamp(1, soundfont.len().max(1));
        let mut shared = vec![Vec::new(); count];
        for (index, position) in soundfont.into_iter().enumerate() {
            if let Some(share) = shared.get_mut(index % count) {
                share.push(position);
            }
        }
        shares.extend(shared.into_iter().filter(|share| !share.is_empty()));
        shares
    }

    /// Whether the strip at `position` (a drum kit's if `drums`) may hear the SoundFont.
    fn needs_soundfont(&self, position: usize, drums: bool) -> bool {
        drums || self.guitars.separate_lanes(position) || self.guitars.slots_of(position).is_empty()
    }

    /// Renders the next `frames` (at most [`BLOCK`]) of the strips in `share` only.
    fn render_share(
        &mut self,
        frames: usize,
        share: &[usize],
        soundfont: bool,
        sounds: &mut [StripSound],
    ) {
        self.advance(self.now());
        if soundfont {
            self.render_soundfont(frames);
        }
        self.render_strings(frames);
        let sources = Sources {
            guitars: &self.guitars,
            instruments: &self.instruments,
        };
        self.mixer.settle_latency(&sources);
        for (&position, sound) in share.iter().zip(sounds) {
            self.mixer
                .mix_strip(position, frames, &sources, &self.synth, sound);
        }
        self.frames = self.frames.saturating_add(frames as u64);
    }

    /// Renders the next `frames` (at most [`BLOCK`]) from strips computed elsewhere, into
    /// the block buffers.
    fn render_strips<'a>(&mut self, frames: usize, sounds: impl Iterator<Item = &'a StripSound>) {
        let now = self.now();
        self.advance(now);
        let sources = Sources {
            guitars: &self.guitars,
            instruments: &self.instruments,
        };
        self.mixer
            .mix_strips(frames, &sources, sounds, &mut self.left, &mut self.right);
        self.finish_block(frames, now);
    }
}

/// Where a share's pieces arrive, and where the used ones go back to.
struct Supply {
    share: Vec<usize>,
    pieces: Receiver<Piece>,
    used: Sender<Piece>,
    piece: Piece,
}

/// Renders `total` frames with several engines and hands them block by block to `out`.
/// `lasts` are the engines that add up, one for each mix wanted of the same strips (with its
/// buses and master, playing); `strips` makes one for a share, given its strips' places in
/// the sequence. `cores` is how many cores to plan for.
pub(crate) fn render_shared(
    lasts: &mut [SynthEngine],
    strips: &(dyn Fn(&[usize]) -> Result<SynthEngine, PlayError> + Sync),
    total: u64,
    cores: usize,
    out: TakeBlock<'_>,
) -> Result<(), PlayError> {
    let shares = lasts
        .first()
        .map_or_else(Vec::new, |last| last.shares(cores));
    std::thread::scope(|scope| {
        let mut workers = Vec::with_capacity(shares.len());
        let mut supplies = Vec::with_capacity(shares.len());
        for share in shares {
            let (send, pieces) = sync_channel(AHEAD);
            let (used, back) = channel();
            supplies.push(Supply {
                share: share.clone(),
                pieces,
                used,
                piece: Vec::new(),
            });
            workers.push(scope.spawn(move || {
                let engine = {
                    let _turn = Turn::take();
                    strips(&share)?
                };
                work(engine, &share, total, &send, &back);
                Ok(())
            }));
        }
        let added = add_up(lasts, &mut supplies, total, out);
        // Whoever still waits to hand a piece over ends now.
        drop(supplies);
        let mut failure = None;
        for worker in workers {
            let ended = worker.join().unwrap_or_else(|_| {
                Err(PlayError::Device(
                    "rendering a track failed unexpectedly".to_owned(),
                ))
            });
            if let Err(error) = ended {
                failure.get_or_insert(error);
            }
        }
        // A worker's failure is why the sum came to nothing.
        failure.map_or(added, Err)
    })
}

/// Renders a share's strips until `total` frames are done or nobody wants them any more.
fn work(
    mut engine: SynthEngine,
    share: &[usize],
    total: u64,
    pieces: &SyncSender<Piece>,
    back: &Receiver<Piece>,
) {
    let soundfont = engine
        .mixer
        .strip_drums()
        .enumerate()
        .any(|(position, drums)| {
            share.contains(&position) && engine.needs_soundfont(position, drums)
        });
    engine.guitars.sound_only(share);
    let mut left = total;
    while left > 0 {
        let mut piece = match back.try_recv() {
            Ok(piece) => piece,
            Err(TryRecvError::Empty) => {
                vec![StripSound::default(); BLOCKS.saturating_mul(share.len())]
            }
            Err(TryRecvError::Disconnected) => return,
        };
        let turn = Turn::take();
        for sounds in piece.chunks_mut(share.len().max(1)) {
            let frames = block_of(&engine, left);
            if frames == 0 {
                break;
            }
            engine.render_share(frames, share, soundfont, sounds);
            left = left.saturating_sub(frames as u64);
        }
        drop(turn);
        if pieces.send(piece).is_err() {
            return;
        }
    }
}

/// Adds the shares' strips up with each of `lasts` and hands the mixes to `out`.
fn add_up(
    lasts: &mut [SynthEngine],
    supplies: &mut [Supply],
    total: u64,
    out: TakeBlock<'_>,
) -> Result<(), PlayError> {
    // Where each strip is found, in the strips' order: its supply, and its place there.
    let mut places: Vec<(usize, usize, usize)> = supplies
        .iter()
        .enumerate()
        .flat_map(|(supply, from)| {
            from.share
                .iter()
                .enumerate()
                .map(move |(place, &position)| (position, supply, place))
        })
        .collect();
    places.sort_unstable();
    let mut left = total;
    while left > 0 {
        for supply in supplies.iter_mut() {
            let piece = supply.pieces.recv().map_err(|_| {
                PlayError::Device("rendering a track ended before the song did".to_owned())
            })?;
            let used = std::mem::replace(&mut supply.piece, piece);
            if !used.is_empty() {
                // Its engine may have finished: then nobody needs the buffers.
                let _ = supply.used.send(used);
            }
        }
        let _turn = Turn::take();
        for block in 0..BLOCKS {
            let frames = lasts.first().map_or(0, |last| block_of(last, left));
            if frames == 0 {
                break;
            }
            for (mix, last) in lasts.iter_mut().enumerate() {
                let sounds = places.iter().filter_map(|&(_, supply, place)| {
                    let supply = supplies.get(supply)?;
                    let at = block
                        .saturating_mul(supply.share.len())
                        .saturating_add(place);
                    supply.piece.get(at)
                });
                last.render_strips(frames, sounds);
                out(
                    mix,
                    last.left.get(..frames).unwrap_or_default(),
                    last.right.get(..frames).unwrap_or_default(),
                )?;
            }
            left = left.saturating_sub(frames as u64);
        }
    }
    Ok(())
}

/// The next block's frames with `left` to go: the same in every engine, as each follows the
/// whole song.
fn block_of(engine: &SynthEngine, left: u64) -> usize {
    match usize::try_from(left).unwrap_or(usize::MAX) {
        0 => 0,
        left => engine.next_block(left),
    }
}
