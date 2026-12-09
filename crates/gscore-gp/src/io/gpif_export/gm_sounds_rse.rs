//! Guitar Pro's RSE defaults for each General MIDI program: the pickup choice and effect
//! chain, and the 16 channel-strip values it writes when it converts a GP3-5 track, read
//! from its own saves of the program probes (2026-12-04). A sound without them (only a
//! `<SoundbankPatch>`) is accepted by Guitar Pro visually but its RSE engine plays
//! nothing, so generated tracks need the whole preset; the channel strip makes a generated
//! acoustic guitar sound and sit like Guitar Pro's own acoustic guitar. Generated; keep in
//! step with `gm_sounds.rs`.

/// The drum kit's extras (`Drumkit-Master`), from Guitar Pro's drums-only save.
pub(crate) const DRUM_RSE: &str = r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M06_DynamicAnalogDynamic"><Parameters>0 0 0.75189 0.38 0.29046 0.4 0.6057 0.5</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.3547 0.343434 0.393939 0.545455 0.474747 0.383838 0.343434 0.363636 0.525253 0.606061 0.686869</Parameters></Effect><Effect id="M05_StudioReverbPlatePercussive"><Parameters>1 0.13 0.3 0.5 0.5</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#;

/// The extras of `program` (clamped to 0-127), or the drum kit's for a drum track.
pub(crate) fn rse(program: i32, percussion: bool) -> &'static str {
    if percussion {
        return DRUM_RSE;
    }
    let index = usize::try_from(program.clamp(0, 127)).unwrap_or(0);
    PROGRAM_RSE.get(index).copied().unwrap_or(DRUM_RSE)
}

/// Guitar Pro's default 16 channel-strip values for each program (the probe's own
/// levels, which differ for some instruments); the volume and pan indices are replaced.
pub(crate) const DRUM_PARAMETERS: &str =
    "0.605 0.65 0.845 0.655 0.865 0.585 0.62 0.09 0.57 0 0.5 0.5 0.66 0.5 0.5 0.5";

pub(crate) fn parameters(program: i32, percussion: bool) -> &'static str {
    if percussion {
        return DRUM_PARAMETERS;
    }
    let index = usize::try_from(program.clamp(0, 127)).unwrap_or(0);
    PROGRAM_PARAMETERS
        .get(index)
        .copied()
        .unwrap_or(DRUM_PARAMETERS)
}

const PROGRAM_PARAMETERS: [&str; 128] = [
    "0.57 0.62 0.62 0.63 0.88 0.5 0.68 0.25 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.68 0.62 0.68 0.79 0.5 0.75 0.28 0.66 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.68 0.73 0.67 0.74 0.5 0.72 0.75 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.85 0.4 0.85 0.68 0.5 0.81 0.79 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.62 0.68 0.62 0.6 0.5 0.62 0.25 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.62 0.62 0.61 0.68 0.5 0.62 0.25 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.62 0.62 0.61 0.61 0.5 0.62 0.31 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.68 0.68 0.62 0.28 0.5 0.62 0.28 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.66 0.66 0.63 0.74 0.5 0.61 0.32 0.58 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.66 0.66 0.63 0.74 0.5 0.61 0.32 0.58 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.66 0.66 0.63 0.74 0.5 0.61 0.32 0.58 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.625 0.085 0.64 0.265 0.5 0.615 0.6 0.625 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.635 0.65 0.83 0.64 0.225 0.5 0.35 0.105 0.645 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.68 0.68 0.62 0.62 0.5 0.61 0.6 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.645 0.65 0.66 0.74 0.5 0.64 0.175 0.575 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.555 0.68 0.68 0.64 0.775 0.5 0.62 0.235 0.545 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.67 0.71 0.635 0.34 0.5 0.5 0.665 0.265 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.585 0.685 0.75 0.63 0.19 0.5 0.625 0.36 0.565 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.585 0.685 0.75 0.63 0.19 0.5 0.625 0.36 0.565 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.685 0.75 0.625 0.185 0.5 0.625 0.36 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.66 0.58 0.58 0.73 0.5 0.56 0.58 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.555 0.68 0.68 0.64 0.775 0.5 0.62 0.235 0.545 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.67 0.66 0.75 0.66 0.72 0.5 0.67 0.23 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.68 1 0.62 0.75 0.5 0.66 0.18 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.68 0.62 0.61 0.72 0.5 0.66 0.17 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.565 0.62 0.565 0.625 0.685 0.5 0.635 0.18 0.575 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.62 0.56 0.62 0.68 0.5 0.625 0.18 0.565 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.68 0.62 0.61 0.72 0.5 0.66 0.17 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.565 0.66 0.755 0.68 0.81 0.5 0.68 0.25 0.55 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.68 0.81 0.97 0.645 0.775 0.5 0.67 0.26 0.615 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.53 0.5 0.5 0.5 0.5 0.5 0.52 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.53 0.5 0.5 0.5 0.5 0.5 0.52 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.62 0.81 0.62 0.25 0.5 0.62 0.3 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.61 0.61 0.87 0.64 0.38 0.5 0.64 0.31 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.57 0.66 0.9 0.62 0.81 0.5 0.6 0.26 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.64 0.85 0.61 0.81 0.5 0.64 0.15 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.62 0.81 0.62 0.25 0.5 0.62 0.3 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.62 0.81 0.62 0.25 0.5 0.62 0.3 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.645 0.67 0.83 0.68 0.755 0.5 0.655 0.28 0.615 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.595 0.665 0.68 0.655 0.775 0.5 0.615 0.355 0.61 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.62 0.81 0.62 0.25 0.5 0.62 0.3 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.62 0.81 0.62 0.25 0.5 0.62 0.3 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.62 0.81 0.62 0.25 0.5 0.62 0.3 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.62 0.81 0.62 0.25 0.5 0.62 0.3 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.61 0.75 0.63 1 0.5 0.64 1 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.61 0.75 0.63 1 0.5 0.64 1 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.61 0.75 0.63 1 0.5 0.64 1 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.64 0.68 0.66 0.89 0.5 0.6 0.25 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.6 0.36 0.61 0.34 0.5 0.61 0.56 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.63 0.57 0.57 0.67 0.5 0.6 0.25 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.66 0.695 0.495 0.655 0.38 0.5 0.65 0.305 0.64 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.6 0.36 0.61 0.34 0.5 0.61 0.56 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.605 0.65 0.7 0.635 0.16 0.5 0.645 0.21 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.6 0.36 0.61 0.34 0.5 0.61 0.56 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.6 0.36 0.61 0.34 0.5 0.61 0.56 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.6 0.36 0.61 0.34 0.5 0.61 0.56 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.575 0.655 0.6 0.62 0.885 0.5 0.625 0.405 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.565 0.655 0.65 0.645 0.965 0.5 0.615 0.275 0.565 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.595 0.615 0.935 0.635 0.89 0.5 0.615 0.355 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.575 0.65 0.655 0.635 0.885 0.5 0.615 0.085 0.555 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.62 0.63 0.58 0.88 0.5 0.67 0.4 0.59 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.57 0.63 0.75 0.58 0.81 0.5 0.63 0.75 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.63 0.68 0.64 0.17 0.5 0.57 0.25 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.65 0.74 0.64 0.89 0.5 0.63 0.38 0.55 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.6 0.55 0.28 0.5 0.58 0.23 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.55 0.61 0.79 0.56 0.77 0.5 0.6 0.5 0.58 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.66 0.58 0.58 0.73 0.5 0.56 0.58 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.55 0.61 0.79 0.56 0.77 0.5 0.6 0.5 0.58 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.66 0.5 0.62 0.61 0.5 0.65 0.49 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.55 0.61 0.79 0.56 0.77 0.5 0.6 0.5 0.58 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.66 0.58 0.58 0.73 0.5 0.56 0.58 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.55 0.61 0.79 0.56 0.77 0.5 0.6 0.5 0.58 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.64 0.68 0.66 0.89 0.5 0.6 0.25 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.64 0.68 0.66 0.89 0.5 0.6 0.25 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.64 0.68 0.66 0.89 0.5 0.6 0.25 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.64 0.68 0.66 0.89 0.5 0.6 0.25 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.64 0.68 0.66 0.89 0.5 0.6 0.25 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.64 0.68 0.66 0.89 0.5 0.6 0.25 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.64 0.68 0.66 0.89 0.5 0.6 0.25 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.59 0.64 0.68 0.66 0.89 0.5 0.6 0.25 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.61 0.4 0.6 0.32 0.5 0.62 0.09 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.56 0.6 0.36 0.61 0.34 0.5 0.61 0.56 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.68 0.68 0.62 0.62 0.5 0.61 0.6 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.68 0.68 0.62 0.62 0.5 0.61 0.6 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.64 0.89 0.64 0.76 0.5 0.62 0.72 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.68 0.68 0.62 0.62 0.5 0.61 0.6 0.56 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.635 0.65 0.83 0.64 0.225 0.5 0.35 0.105 0.645 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.58 0.63 0.68 0.64 0.17 0.5 0.57 0.25 0.57 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.62 0.81 0.62 0.25 0.5 0.62 0.3 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.55 0.61 0.79 0.56 0.77 0.5 0.6 0.5 0.58 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.635 0.65 0.83 0.64 0.225 0.5 0.35 0.105 0.645 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.66 0.66 0.63 0.74 0.5 0.61 0.32 0.58 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.635 0.65 0.83 0.64 0.225 0.5 0.35 0.105 0.645 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.635 0.65 0.83 0.64 0.225 0.5 0.35 0.105 0.645 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.635 0.65 0.83 0.64 0.225 0.5 0.35 0.105 0.645 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.635 0.65 0.83 0.64 0.225 0.5 0.35 0.105 0.645 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.6 0.68 1 0.62 0.75 0.5 0.66 0.18 0.6 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.66 0.58 0.58 0.73 0.5 0.56 0.58 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.66 0.58 0.58 0.73 0.5 0.56 0.58 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.66 0.58 0.58 0.73 0.5 0.56 0.58 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.66 0.58 0.58 0.73 0.5 0.56 0.58 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.66 0.58 0.58 0.73 0.5 0.56 0.58 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.62 0.66 0.58 0.58 0.73 0.5 0.56 0.58 0.62 0 0.5 0.5 0.58 0.5 0.5 0.5",
    "0.595 0.665 0.68 0.655 0.775 0.5 0.615 0.355 0.61 0 0.5 0.5 0.58 0.5 0.5 0.5",
];

/// By General MIDI program.
const PROGRAM_RSE: [&str; 128] = [
    // 0
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.76666 0.262626 0.353535 0.474747 0.474747 0.474747 0.474747 0.474747 0.474747 0.474747 0.474747</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30475 0.4 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.4619 0.21427 0.68093</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 1
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M13_ModulationDigitalChorus"><Parameters>0.5 0.5 0.5 0.14</Parameters></Effect><Effect id="M09_GraphicEQ15Band"><Parameters>1 0 0.85 0.265306 0.265306 0.387755 0.326531 0.5 0.387755 0.326531 0.387755 0.326531 0.44898 0.755102 0.693878 0.714286 0.673469 0.673469</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.48 0.27 0.25712</Parameters></Effect><Effect id="M03_StudioReverbRoomStudioA"><Parameters>0.74 0.33 0.4 0.87 0</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 2
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.45237 0 0.181818 0.383838 0.494949 0.494949 0.424242 0.585859 0.666667 0.787879 0.767677</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>0.81 0.33 0.4 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>1 0 0.01904</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 3
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.5 0.494949 0.494949 0.494949 0.494949 0.555556 0.666667 0.646465 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M05_StudioReverbPlatePercussive"><Parameters>1 0.3 0.4 0.25 0.3</Parameters></Effect><Effect id="A02_ComboAmericanClean"><Parameters>0 0.52 0.73 0.31333 0.16 0 0</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0 0.17614</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 4
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.30949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.666667 0.69697 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30475 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 5
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M13_ModulationDigitalChorus"><Parameters>0.18 0.78 0.21 0.62</Parameters></Effect><Effect id="M09_GraphicEQ15Band"><Parameters>1 0 0.85 0 0 0.0612245 0.326531 0.5 0.387755 0.326531 0.387755 0.326531 0.510204 0.5 0.510204 0.591837 0.612245 0.673469</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.75 0.63 0.21903</Parameters></Effect><Effect id="M02_StudioReverbHallSmallTheater"><Parameters>1 0.24 0.1 0.06 0.62</Parameters></Effect><Effect id="E22_VibratoVibe"><Parameters>0 0.09 1</Parameters></Effect><Effect /></EffectChain>"#,
    // 6
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.5 0 0.0808081 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 7
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E30_EqGEq"><Parameters>0 0.342857 0.5 0.628571 0.857143 0.4 0 0.742857</Parameters></Effect><Effect id="A01_ComboTop30"><Parameters>0.75 0.6 0.34 1 0.2 0.31 0 0</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.62 0.5 0</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 8
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.84285 0 0.242424 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 9
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.5 0 0 0 0.161616 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="A02_ComboAmericanClean"><Parameters>0.12 0.5 0.5 0.385 0 0 0</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.47142</Parameters></Effect><Effect id="M05_StudioReverbPlatePercussive"><Parameters>0.78 0.3 0.4 0 0.3</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 10
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M09_GraphicEQ15Band"><Parameters>1 0 0.5 0.262626 0.262626 0.494949 0.323232 0.494949 0.383838 0.494949 0.383838 0.323232 0.585859 0.494949 0.444444 0.525253 0.666667 0.666667</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.45 0.02 0.38566</Parameters></Effect><Effect id="M03_StudioReverbRoomStudioA"><Parameters>1 0.26 0.4 0.87 0.2</Parameters></Effect><Effect id="E15_ChorusEnsemble"><Parameters>0.29 0.79 0.16</Parameters></Effect><Effect id="M12_DelayDigitalDelay"><Parameters>0.12 0.4 0.08</Parameters></Effect><Effect /></EffectChain>"#,
    // 11
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.42378 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="E23_TremoloOpto"><Parameters>0.64285 0.13329</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 12
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M09_GraphicEQ15Band"><Parameters>1 0 0.5 0 0 0.525253 0.494949 0.555556 0.555556 0.585859 0.484848 0 0.545455 0.444444 0.444444 0.262626 0 0</Parameters></Effect><Effect id="M06_DynamicAnalogDynamic"><Bypass /><Parameters>0 0 0.23 0.43 0.67 0.22 0.39523 0.45618</Parameters></Effect><Effect id="M02_StudioReverbHallSmallTheater"><Parameters>1 0.35 0 0 0.6</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.75237 0.0238 0.24759</Parameters></Effect><Effect id="M02_StudioReverbHallSmallTheater"><Parameters>1 0.2 0.5 0.5 0.37</Parameters></Effect><Effect /></EffectChain>"#,
    // 13
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.5 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 14
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M13_ModulationDigitalChorus"><Parameters>0.5 0.5 0.5 0.14</Parameters></Effect><Effect id="M09_GraphicEQ15Band"><Parameters>1 0 0.85 0.265306 0.265306 0.387755 0.326531 0.5 0.387755 0.326531 0.387755 0.326531 0.510204 0.5 0.510204 0.591837 0.673469 0.673469</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.45 0 0.16189</Parameters></Effect><Effect id="M03_StudioReverbRoomStudioA"><Parameters>0.73 0.74 0.22 0.09 0.37</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 15
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E30_EqGEq"><Parameters>0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.474747</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.21428 0.32998</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.44 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 16
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.56661 0.272727 0.333333 0.494949 0.494949 0.494949 1 1 1 1 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 17
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E27_CompressorSorr"><Parameters>0.5 0.6</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.575 0 0.262626 0.272727 0.30303 0.323232 0.272727 0.616162 0.30303 0.727273 0.969697</Parameters></Effect><Effect id="A12_SpeakerRotary"><Parameters>0 0.34 0.25 0.5 0.5 0.5 0.5 0.5 0.5 0.4 0.4 0.3 0.7</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.65472</Parameters></Effect><Effect id="M03_StudioReverbRoomStudioA"><Parameters>0.62 0.9 0.25 0.4 0.3</Parameters></Effect><Effect /></EffectChain>"#,
    // 18
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E06_DistortionRat"><Parameters>0 1 0.62</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.575 0 0.262626 0.272727 0.30303 0.323232 0.272727 0.616162 0.30303 0.727273 0.969697</Parameters></Effect><Effect id="A12_SpeakerRotary"><Parameters>0 0.34 0.25 0.5 0.5 0.5 0.5 0.5 0.5 0.4 0.4 0.3 0.7</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.82332</Parameters></Effect><Effect id="M03_StudioReverbRoomStudioA"><Parameters>0.62 1 0.25 0.4 0.3</Parameters></Effect><Effect /></EffectChain>"#,
    // 19
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="A12_SpeakerRotary"><Parameters>0 0.34 0.25 0.494949 0.5 0.5 0.5 0.5 0.5 0.4 0.4 0.3 0.7</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.575 0 0.262626 0.30303 0.30303 0.323232 0.636364 0.616162 0.646465 0.606061 0.363636</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.42379</Parameters></Effect><Effect id="M03_StudioReverbRoomStudioA"><Parameters>1 0.6 0.25 0.4 0.3</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 20
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.75 0.625 0.625 0.625 0.625 0.625 0.625 0.625 0.625 0.625 0.625</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.47141</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.34 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 21
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E30_EqGEq"><Parameters>0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.676768</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.62855</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.43 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 22
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.22142 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M01_StudioReverbHallConcertHall"><Parameters>1 0.5 0.3 0.5 0.3 0.05</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 23
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E30_EqGEq"><Parameters>0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.685714</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.69999</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.43 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 24
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E30_EqGEq"><Parameters>0 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.525253</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.21428 0.79709</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.27713 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 25
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E30_EqGEq"><Parameters>0.121212 0.484848 0.484848 0.484848 0.484848 0.585859 0.585859 0.69697</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.23333 0.6142</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.43 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 26
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="A02_ComboAmericanClean"><Parameters>0.73 0.54 0.58 0.29 0 0 0</Parameters></Effect><Effect id="M01_StudioReverbHallConcertHall"><Parameters>0.5 0.08855 0.09284 0.5 0.6 0</Parameters></Effect><Effect id="E30_EqGEq"><Parameters>0.373737 0.484848 0.484848 0.484848 0.484848 0.323232 0.151515 0.606061</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.53809 0.17619 0.81903</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 27
    r#"<Pickups><OverloudPosition>1</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="A01_ComboTop30"><Parameters>0.61 0.59 0.38 0.511667 0.21 0.29 0 0</Parameters></Effect><Effect id="E30_EqGEq"><Parameters>0.161616 0.464646 0.464646 0.464646 0.464646 0.464646 0.464646 0.606061</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.59523 0.15714 0.66187</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 28
    r#"<Pickups><OverloudPosition>1</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="A01_ComboTop30"><Parameters>0.61 0.59 0.38 0.511667 0.21 0.29 0 0</Parameters></Effect><Effect id="E30_EqGEq"><Parameters>0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.541667</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 29
    r#"<Pickups><OverloudPosition>4</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E03_OverdriveScreamer"><Parameters>0.84 0.5 0.84</Parameters></Effect><Effect id="A05_StackBritishVintage"><Parameters>0.85 0.67 0.36 0.66 0.52</Parameters></Effect><Effect id="E30_EqGEq"><Parameters>0.494949 0.373737 0.494949 0.40404 0.484848 0.484848 0.484848 0.363636</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 30
    r#"<Pickups><OverloudPosition>2</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E03_OverdriveScreamer"><Parameters>0.85 0 0.67</Parameters></Effect><Effect id="A06_StackBritishStack"><Parameters>1 0.91 0.67 0.32 0.69 0.51 0.95 0</Parameters></Effect><Effect id="E30_EqGEq"><Parameters>0.171717 0.474747 0.474747 0.474747 0.474747 0.474747 0.474747 0.222222</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 31
    r#"<Pickups><OverloudPosition>2</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E03_OverdriveScreamer"><Parameters>0.85 0 0.67</Parameters></Effect><Effect id="A06_StackBritishStack"><Parameters>1 0.91 0.67 0.32 0.69 0.51 0.95 0</Parameters></Effect><Effect id="E30_EqGEq"><Parameters>0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.161616</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 32
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E31_EqBEq"><Parameters>0.555556 0.606061 0.494949 0.494949 0.494949 0.494949 0.494949 0.676768</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.21428 0.40475 0.26666</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.44 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 33
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="A10_StackClassic"><Parameters>0.45 0 0 0.63 0.37 0.39 0.39 0.54808</Parameters></Effect><Effect id="E31_EqBEq"><Parameters>0.656566 0.59596 0.59596 0.676768 0.666667 0.616162 0.707071 0.181818</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.7 0.64856 0.80469</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 34
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="A10_StackClassic"><Parameters>0.45 0 0 0.63 0.37 0.39 0.39 0.71</Parameters></Effect><Effect id="E31_EqBEq"><Parameters>0.656566 0.59596 0.59596 0.676768 0.333333 0.616162 0.707071 0.636364</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 35
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="A10_StackClassic"><Parameters>0.45 0 0 0.63 0.37 0.39 0.39 0.71</Parameters></Effect><Effect id="E31_EqBEq"><Parameters>0.656566 0.59596 0.59596 0.676768 0.333333 0.616162 0.707071 0.555556</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 36
    r#"<Pickups><OverloudPosition>3</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E27_CompressorSorr"><Parameters>0.5 0.6</Parameters></Effect><Effect id="A11_StackAural"><Parameters>0.45 0.786295 0.63 0.707071 0.63 0.616162 0.76 0.333333 0.64 0.767677 0.99 0.834681 0.6</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.62 0 0.494949 0.555556 0.555556 0.494949 0.272727 0.494949 0.747475 0.606061 0.686869</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.68 0.11 0.28519</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 37
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E31_EqBEq"><Parameters>0.0285714 0.542857 0.571429 0.542857 0.6 0 0 0.4</Parameters></Effect><Effect id="A10_StackClassic"><Parameters>0.44 0 0 0.65 0.36 0.05 0.66 1</Parameters></Effect><Effect id="M06_DynamicAnalogDynamic"><Parameters>0 0 0.59 0 0.4 0.6 0.45475 0.46141</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 38
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E31_EqBEq"><Parameters>0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.242424</Parameters></Effect><Effect /><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 39
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E31_EqBEq"><Parameters>0.383838 0.525253 0.494949 0.525253 0.494949 0.69697 0.636364 0</Parameters></Effect><Effect /><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 40
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.96188 0.494949 0.494949 0.494949 0.494949 0.494949 0.363636 0.494949 0.444444 0.808081 0.606061</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 41
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.37616 0.494949 0.494949 0.606061 0.414141 0.333333 0.414141 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 42
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.40476 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 43
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.47498 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29522 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 44
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M07_DynamicClassicDynamic"><Parameters>0.72 0.5 0.55</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.5 0.612245 0.55102 0.489796 0.489796 0.428571 0.306122 0.408163 0.530612 0.55102 0.612245</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect id="M09_GraphicEQ15Band"><Parameters>0 0 0.44663 0 0 0 0 0 0.484848 0.545455 0.444444 0.464646 0.424242 0.363636 0.525253 0.606061 0.686869 0.707071</Parameters></Effect><Effect id="M01_StudioReverbHallConcertHall"><Parameters>1 0.6 0.35 0.5 0.6 0</Parameters></Effect><Effect /></EffectChain>"#,
    // 45
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E28_PitchOctaver"><Parameters>0.86 0 0.89</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.76 0 0 0.367347 0.387755 0.469388 0.714286 0.673469 0.530612 0.387755 0.265306</Parameters></Effect><Effect id="E15_ChorusEnsemble"><Parameters>1 0.24 1</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>1 0.78 0.16617</Parameters></Effect><Effect id="M02_StudioReverbHallSmallTheater"><Parameters>1 0.6 0.27 0.23 0.92</Parameters></Effect><Effect /></EffectChain>"#,
    // 46
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.78809 0.616162 0.494949 0.616162 0.616162 0.474747 0.616162 0.616162 0.616162 0.616162 0.616162</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 47
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.75 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.23333 0.5</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 48
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.79523 0.272727 0.444444 0.494949 0.585859 0.494949 0.494949 0.5 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 49
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M07_DynamicClassicDynamic"><Parameters>0.72 0.5 0.55</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.5 0.612245 0.55102 0.489796 0.489796 0.428571 0.306122 0.408163 0.530612 0.55102 0.612245</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect id="M09_GraphicEQ15Band"><Parameters>0 0 0.40856 0 0 0 0 0 0.484848 0.545455 0.444444 0.464646 0.424242 0.363636 0.525253 0.606061 0.686869 0.707071</Parameters></Effect><Effect id="M01_StudioReverbHallConcertHall"><Parameters>1 0.6 0.35 0.5 0.6 0</Parameters></Effect><Effect /></EffectChain>"#,
    // 50
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.6119 0.666667 0.666667 0.666667 0.666667 0.666667 0.666667 0.494949 0.414141 0.555556 0.444444</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 51
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M07_DynamicClassicDynamic"><Parameters>0.72 0.5 0.55</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.5 0.606061 0.545455 0.525253 0.555556 0.525253 0.555556 0.383838 0.444444 0.717172 0.828283</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect id="M09_GraphicEQ15Band"><Parameters>0 0 0.36094 0 0 0 0 0 0.484848 0.545455 0.444444 0.464646 0.424242 0.363636 0.333333 0.414141 0 0</Parameters></Effect><Effect id="M01_StudioReverbHallConcertHall"><Parameters>1 0.6 0.35 0.5 0.6 0</Parameters></Effect><Effect /></EffectChain>"#,
    // 52
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.25 0.5 0.5 0.5 0.5 0.346939 0.612245 0.632653 0.5 0.693878 0.5</Parameters></Effect><Effect id="M13_ModulationDigitalChorus"><Parameters>0.28 0.5 0.5 0.64</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.2619 0.5</Parameters></Effect><Effect id="M02_StudioReverbHallSmallTheater"><Parameters>0.85 0.6 0.5 0.5 0.6</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 53
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.25 0.5 0.5 0.5 0.5 0.346939 0.612245 0.632653 0.5 0.693878 0.5</Parameters></Effect><Effect id="M13_ModulationDigitalChorus"><Parameters>0.28 0.5 0.5 0.19237</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.87142 0.72857 0.42425</Parameters></Effect><Effect id="M02_StudioReverbHallSmallTheater"><Parameters>1 0.22857 0.5 0.5 0.6</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 54
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.69044 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.585859 0 0.494949</Parameters></Effect><Effect id="E15_ChorusEnsemble"><Parameters>0.15714 0.53808 0</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 55
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.43095 0.494949 0.494949 0.494949 0.494949 0.747475 0.747475 0.616162 0.666667 0.525253 0.262626</Parameters></Effect><Effect id="M13_ModulationDigitalChorus"><Parameters>0.28 0.68 0.5 1</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.8238 0.15713 0.14522</Parameters></Effect><Effect id="M02_StudioReverbHallSmallTheater"><Parameters>1 0.6 0.5 0.5 0.6</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 56
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.60595 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.69697 0.666667 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.43333 0.18571 0.42378</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 57
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.625 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.46189 0.18571 0.45237</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 58
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.67261 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.69697 0.69697 0.494949 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.19523 0.37614</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 59
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.625 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.13809 0.29043</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 60
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.2238 0.44281</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.21187 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 61
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.625 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.13808 0.33806</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 62
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.75 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.17619 0.36666</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 63
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.52 0.5 0.5 0.5 0.5 0.346939 0.612245 0.632653 0.5 0.693878 0.5</Parameters></Effect><Effect id="M13_ModulationDigitalChorus"><Parameters>0.28 0.5 0.5 1</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.1238 0.26521</Parameters></Effect><Effect id="M02_StudioReverbHallSmallTheater"><Parameters>0.80475 0.34619 0.11 0 0.6</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 64
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.666667 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.23332 0.34758</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 65
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.666667 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.16666 0.34761</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 66
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.666667 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.25234 0.5285</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.17142 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 67
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.666667 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333 0.583333</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.23333 0.33808</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.20951 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 68
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.75 0.625 0.625 0.625 0.625 0.625 0.625 0.625 0.625 0.625 0.625</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.6333 0.17618 0.48086</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.34 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 69
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.625 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.38569 0.19523 0.5</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.55 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 70
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.666667 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.20476 0.38571</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 71
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.625 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.19523 0.42378</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 72
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.638333 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.33809 0.21428 0.51903</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 73
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.638333 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.38571 0.2238 0.54761</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 74
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.666667 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.19523 0.38568</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 75
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.638333 0.494949 0.494949 0.494949 0.494949 0.494949 0.69697 0.666667 0.69697 0.606061 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.4714</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 76
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.666667 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.29047 0.42377</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 77
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.638333 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.16666 0.40476</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 78
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.666667 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.23333 0.40473</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 79
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.638333 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.17619 0.42378</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 80
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.25 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.23333 0.25235</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 81
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.21189 0.494949 0.363636 0.242424 0.333333 0.494949 0.494949 0.525253 0.717172 0.777778 0.606061</Parameters></Effect><Effect id="E15_ChorusEnsemble"><Parameters>0.35714 0.6619 0.81904</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 82
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.13571 0.494949 0.494949 0.494949 0.494949 0.414141 0.494949 0.494949 0.747475 0.69697 0.747475</Parameters></Effect><Effect id="E17_ChorusBChorus"><Parameters>0.3 0.5 0.91427</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.20476 0.37617</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 83
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.13571 0 0 0 0.525253 0 0 0 0 0.494949 0.494949</Parameters></Effect><Effect id="E17_ChorusBChorus"><Parameters>0.1 0.41428 1</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.35712 0.21426 0.25231</Parameters></Effect><Effect /><Effect /></EffectChain>"#,
    // 84
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.25 0 0 0.272727 0.111111 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.20476 0.16664</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 85
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.27857 0.494949 0.494949 0.272727 0.222222 0.383838 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.21428 0.45234</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 86
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.4619 0.494949 0.494949 0.494949 0.222222 0.222222 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect id="E16_ChorusString"><Parameters>0.5 1</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 87
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.24284 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.66185 0.11904 0.20475</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 88
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.5 0 0 0.414141 0.363636 0.555556 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.36664 0.5</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6857 0.62856 0.9 0.99999</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 89
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M07_DynamicClassicDynamic"><Parameters>0.18568 0.64282 0.41181</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.64285 0.494949 0.494949 0.494949 0.333333 0.242424 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>0.99998 0.7619 0.82857 0.5 0.21903</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 90
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M07_DynamicClassicDynamic"><Parameters>0.20474 0.85236 0.44046</Parameters></Effect><Effect id="E17_ChorusBChorus"><Parameters>0.3 0.5 0.4</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 91
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M07_DynamicClassicDynamic"><Parameters>0.64282 0.18569 0.38095</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.74759 0.333333 0.494949 0.494949 0.383838 0 0.494949 0.494949 0.414141 0.383838 0.242424</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 92
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.5 0.494949 0.494949 0.494949 0.242424 0.222222 0.494949 0.494949 0.494949 0.0808081 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.27142 0.60473 0.99519</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 93
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.13809 0.64044</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 94
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M07_DynamicClassicDynamic"><Parameters>0.31903 0.69522 0.52618</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.66187 0.494949 0.494949 0.494949 0.414141 0.272727 0.494949 0.494949 0.717172 0.777778 0.888889</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.91428 0.4 0.5 0.55238</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 95
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M07_DynamicClassicDynamic"><Parameters>0.31903 0.10473 0.39283</Parameters></Effect><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.75238 0.494949 0.494949 0.494949 0.414141 0.272727 0.494949 0.494949 0.222222 0.222222 0</Parameters></Effect><Effect id="M05_StudioReverbPlatePercussive"><Parameters>1 0.5 0.3 0.5 0.5</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 96
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.4619 0.484848 0.484848 0.484848 0.484848 0.484848 0.484848 0.484848 0.484848 0.484848 0.484848</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.87618</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 97
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.32618 0.474747 0.474747 0.474747 0.474747 0.474747 0.474747 0.474747 0.474747 0.474747 0.474747</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 98
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.32619 0.484848 0.484848 0.484848 0.484848 0.484848 0.484848 0.484848 0.484848 0.484848 0.484848</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 99
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.3738 0 0 0 0 0.474747 0.484848 0.484848 0.484848 0.484848 0.484848</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.31428 0.4 0.5 0.7619</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 100
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.70476 0 0 0 0.30303 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.7238 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.73809 0.5 0.5</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 101
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.44047 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 102
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.44047 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 103
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.78809 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect id="E24_TremoloBias"><Parameters>0.5 0.44761</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 104
    r#"<Pickups><OverloudPosition>1</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="A01_ComboTop30"><Parameters>0.61 0.59 0.38 0.511667 0.21 0.29 0 0</Parameters></Effect><Effect id="E30_EqGEq"><Parameters>0.333333 0.444444 0.484848 0.484848 0.484848 0.484848 0.484848 0.666667</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 105
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E30_EqGEq"><Parameters>0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.685714</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.53809 0.2619 0.34902</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.44 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 106
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E30_EqGEq"><Parameters>0.050505 0.242424 0.161616 0.494949 0.494949 0.494949 0.494949 0.585859</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.7</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.44 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 107
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E30_EqGEq"><Parameters>0 0.363636 0.494949 0.494949 0.494949 0.494949 0.494949 0.858586</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.28095 0.17618 0.5776</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.44 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 108
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.7 0.494949 0.717172 0.494949 0.666667 0.717172 0.69697 0.494949 0.242424 0.444444 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.43329 0.21427 0.738</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 109
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.666667 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5 0.5</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.15713 0.37616</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 110
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.33809 0.494949 0.494949 0.494949 0.494949 0.777778 0.777778 0.828283 0.747475 0.444444 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.33809 0.19523 0.59521</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 111
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.45737 0 0 0.161616 0.333333 0.414141 0.69697 0.828283 0.777778 0.525253 0.494949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.32855 0.16666 0.56665</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 112
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.75 0 0 0.585859 0.666667 0.474747 0.666667 0.666667 0.666667 0.666667 0.666667</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.33809 0.17619 0.66189</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 113
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.73095 0.131313 0.222222 0.272727 0.666667 0.666667 0.666667 0.666667 0.666667 0.666667 0.666667</Parameters></Effect><Effect /><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 114
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.75 0 0.242424 0.242424 0.30303 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.12856 0.43331</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 115
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.68332 0.616162 0.616162 0.616162 0.616162 0.777778 0.717172 0.616162 0.272727 0.222222 0.616162</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.52856 0.14761 0.45236</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 116
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.75 0.625 0.625 0.625 0.625 0.625 0.625 0.625 0.625 0.625 0.625</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.57618 0.54759 0.26185</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 117
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.7595 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162 0.414141 0.383838 0.191919</Parameters></Effect><Effect /><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 118
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.70238 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162</Parameters></Effect><Effect /><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 119
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.90238 0 0 0.525253 0.666667 0.666667 0.666667 0.666667 0.666667 0.666667 0.666667</Parameters></Effect><Effect /><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 120
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="E30_EqGEq"><Parameters>0 0.333333 0.494949 0.494949 0.494949 0.494949 0.494949 0.555556</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.75238</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.43 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 121
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.47141 0.272727 0.333333 0.494949 0 0 0.131313 0 0.272727 0.969697 1</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.21428 0.10949</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 122
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 0 0.3238 0 0.191919 0.111111 0.363636 0.494949 0.494949 0.494949 0.888889 0.666667 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.5 0.7</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 123
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>1 1 0.47618 0 0 0 0 0.474747 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.31904 0.5</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 124
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.73095 0.494949 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 125
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.33332 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949 0.494949</Parameters></Effect><Effect id="M07_DynamicClassicDynamic"><Parameters>0.5 0.19523 0.46187</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.6 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /></EffectChain>"#,
    // 126
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.5 0.494949 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162 0.616162</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.30476 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
    // 127
    r#"<Pickups><OverloudPosition>0</OverloudPosition><Volumes>1 1</Volumes><Tones>1 1</Tones></Pickups><EffectChain><Effect id="M08_GraphicEQ10Band"><Parameters>0 0 0.79761 0.494949 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758 0.575758</Parameters></Effect><Effect id="M04_StudioReverbRoomAmbience"><Parameters>1 0.29523 0.4 0.5 0.2</Parameters></Effect><Effect /><Effect /><Effect /><Effect /></EffectChain>"#,
];
