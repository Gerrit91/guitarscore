//! The diff golden scenarios built from `testdata/basic/` edits, through the real diff
//! engines.

use super::*;
use gscore_play::StringKind;
use gscore_sound_state::chain_settings::{
    BlockChoice, BlockSetting, ChainSetting, CompModelSetting, Tone,
};
use gscore_sound_state::settings::{PresetTone, ReverbBus, StringSound};
use gscore_sound_state::state::{Buses, SongState, TrackIdentity, TrackSound, TrackState, encode};

#[test]
fn diff_fret_golden() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited(
        "basic/steel_guitar_dadgad.gp",
        &["set_fret track=1 measure=1 beat=1 string=6 fret=7"],
    );
    check_golden("diff_fret", &render_pair(&old, &new));
}

#[test]
fn diff_inserted_bars_golden() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited(
        "basic/steel_guitar_dadgad.gp",
        &["insert_measure measure=2"],
    );
    check_golden("diff_inserted_bars", &render_pair(&old, &new));
}

#[test]
fn diff_deleted_bars_golden() {
    let old = edited(
        "basic/steel_guitar_dadgad.gp",
        &["insert_measure measure=2"],
    );
    let new = load("basic/steel_guitar_dadgad.gp");
    check_golden("diff_deleted_bars", &render_pair(&old, &new));
}

#[test]
fn diff_added_track_golden() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited(
        "basic/steel_guitar_dadgad.gp",
        &[
            "duplicate_track track=1",
            "rename_track track=2 name=Rhythm",
        ],
    );
    check_golden("diff_added_track", &render_pair(&old, &new));
}

#[test]
fn diff_renamed_track_golden() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited(
        "basic/steel_guitar_dadgad.gp",
        &["rename_track track=1 name=Lead"],
    );
    check_golden("diff_renamed_track", &render_pair(&old, &new));
}

#[test]
fn diff_tempo_section_golden() {
    let old = load("basic/note_lengths.gp");
    let new = edited(
        "basic/note_lengths.gp",
        &[
            "set_tempo tempo=90",
            "set_measure_tempo measure=3 tempo=100",
            "set_section measure=3 title=Intro",
        ],
    );
    check_golden("diff_tempo_section", &render_pair(&old, &new));
}

#[test]
fn diff_sound_knob_golden() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited(
        "basic/steel_guitar_dadgad.gp",
        &[
            "set_track_volume track=1 volume=80",
            "set_track_pan track=1 pan=40",
        ],
    );
    check_golden("diff_sound_knob", &render_pair(&old, &new));
}

fn steel_tone(chain: ChainSetting) -> PresetTone {
    PresetTone::of(
        25,
        &Tone {
            kind: StringKind::Steel,
            sound: StringSound::from(gscore_guitar::GuitarModel::Steel.strings()),
            chain,
        },
    )
}

fn with_sound_state(song: Song, state: &SongState) -> Song {
    song.with_notes(encode(song.notes().map(str::to_owned), Some(state)))
}

fn track_state(song: &Song, track: usize, tone: PresetTone) -> TrackState {
    TrackState {
        track,
        identity: TrackIdentity::of(song, track),
        sound: TrackSound {
            tone: Some(tone),
            ..TrackSound::default()
        },
    }
}

#[test]
fn diff_chain_block_golden() {
    let base = load("basic/steel_guitar_dadgad.gp");
    let added = edited(
        "basic/steel_guitar_dadgad.gp",
        &[
            "duplicate_track track=1",
            "rename_track track=2 name=Rhythm",
        ],
    );

    let mut old_amp = BlockSetting::of(BlockChoice::Amp);
    old_amp.drive = 4.5;
    let mut old_chain = ChainSetting::default();
    old_chain.blocks[0] = old_amp;

    let mut new_chain = old_chain.clone();
    if let Some(amp) = new_chain.blocks.first_mut() {
        amp.drive = 6.0;
    }
    let mut delay = BlockSetting::of(BlockChoice::Delay);
    delay.delay_sync = false;
    delay.delay_ms = 380.0;
    delay.mix = 0.25;
    if let Some(slot) = new_chain.blocks.get_mut(2) {
        *slot = delay;
    }

    let mut old_reverb = ReverbBus::default();
    old_reverb.block.size = 2.0;
    let mut new_reverb = old_reverb.clone();
    new_reverb.block.size = 3.0;

    let mut old_master_block = BlockSetting::of(BlockChoice::Compressor);
    old_master_block.comp_model = CompModelSetting::Bus;
    old_master_block.comp_threshold_db = -18.0;
    let mut old_master = ChainSetting::default();
    old_master.blocks[0] = old_master_block;
    let mut new_master = old_master.clone();
    if let Some(block) = new_master.blocks.first_mut() {
        block.comp_threshold_db = -20.0;
    }

    let old_state = SongState::new(
        vec![track_state(&base, 0, steel_tone(old_chain))],
        Buses {
            reverb: Some(old_reverb),
            master: Some(old_master),
            ..Buses::default()
        },
        Vec::new(),
        None,
    )
    .expect("the old sound state is not empty");
    let new_state = SongState::new(
        vec![
            track_state(&added, 0, steel_tone(new_chain)),
            track_state(&added, 1, steel_tone(ChainSetting::default())),
        ],
        Buses {
            reverb: Some(new_reverb),
            master: Some(new_master),
            ..Buses::default()
        },
        Vec::new(),
        None,
    )
    .expect("the new sound state is not empty");

    let old = with_sound_state(base, &old_state);
    let new = with_sound_state(added, &new_state);
    check_golden("diff_chain_block", &render_pair(&old, &new));
}

#[test]
fn diff_layout_golden() {
    let old = load("basic/note_lengths.gp");
    let new = edited(
        "basic/note_lengths.gp",
        &["set_page_setup width=216 height=279"],
    );
    check_golden("diff_layout", &render_pair(&old, &new));
}

#[test]
fn diff_identical_golden() {
    let song = load("basic/steel_guitar_dadgad.gp");
    check_golden("diff_identical", &render_pair(&song, &song));
}

#[test]
fn color_paints_removed_values_red_and_added_values_green() {
    let old = load("basic/steel_guitar_dadgad.gp");
    let new = edited("basic/steel_guitar_dadgad.gp", &["set_tempo tempo=90"]);
    let (song_diff, sound_diff) = diff_of(&old, &new);
    let options = RenderOptions {
        old_label: "old.gp".to_owned(),
        new_label: "new.gp".to_owned(),
        width: 100,
        paint: Paint::new(ColorChoice::Always.enabled(false)),
        tab_only: false,
    };
    let out = render_diff(&old, &new, &song_diff, &sound_diff, &options);
    assert!(out.contains("\x1b[31m120 BPM\x1b[0m"), "{out}");
    assert!(out.contains("\x1b[32m90 BPM\x1b[0m"), "{out}");
}
