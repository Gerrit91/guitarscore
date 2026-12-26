//! Rasgueados: a chord rolled by the fingers of the right hand, one after the other, as in
//! flamenco. Guitar Pro has 18 patterns, each with its fingers, their directions and rhythm.

use gscore_gp::Beat;

use crate::effects::StrokeDirection;
use crate::views::BeatView;

/// One stroke of a [`Rasgueado`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RasgueadoStroke {
    /// The finger, as written for the right hand: `p` thumb, `i` index, `m` middle, `a` ring,
    /// `e` little finger.
    pub finger: char,
    /// Which way it goes over the strings; `None` strikes the lowest string alone.
    pub direction: Option<StrokeDirection>,
    /// Its share of the beat, against the shares of the others.
    pub share: u8,
}

/// How a chord is rolled over its beat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rasgueado {
    /// No pattern named (Guitar Pro 5 has only the sign): three quick strikes.
    Plain,
    Ii,
    Mi,
    MiiTriplet,
    MiiAnapaest,
    PmpTriplet,
    PmpAnapaest,
    PeiTriplet,
    PeiAnapaest,
    PaiTriplet,
    PaiAnapaest,
    AmiTriplet,
    AmiAnapaest,
    Ppp,
    Amii,
    Amip,
    Eami,
    Eamii,
    Peami,
}

const fn stroke(finger: char, direction: StrokeDirection, share: u8) -> RasgueadoStroke {
    RasgueadoStroke {
        finger,
        direction: Some(direction),
        share,
    }
}

use StrokeDirection::{Down, Up};

impl Rasgueado {
    /// Guitar Pro's patterns, in the order its window shows them.
    pub const PATTERNS: [Rasgueado; 18] = [
        Rasgueado::Ii,
        Rasgueado::Mi,
        Rasgueado::MiiTriplet,
        Rasgueado::MiiAnapaest,
        Rasgueado::PmpTriplet,
        Rasgueado::PmpAnapaest,
        Rasgueado::PeiTriplet,
        Rasgueado::PeiAnapaest,
        Rasgueado::PaiTriplet,
        Rasgueado::PaiAnapaest,
        Rasgueado::AmiTriplet,
        Rasgueado::AmiAnapaest,
        Rasgueado::Ppp,
        Rasgueado::Amii,
        Rasgueado::Amip,
        Rasgueado::Eami,
        Rasgueado::Eamii,
        Rasgueado::Peami,
    ];

    /// The name Guitar Pro stores; `None` for a plain one.
    pub fn stored(self) -> Option<&'static str> {
        Some(match self {
            Rasgueado::Plain => return None,
            Rasgueado::Ii => "ii_1",
            Rasgueado::Mi => "mi_1",
            Rasgueado::MiiTriplet => "mii_1",
            Rasgueado::MiiAnapaest => "mii_2",
            Rasgueado::PmpTriplet => "pmp_1",
            Rasgueado::PmpAnapaest => "pmp_2",
            Rasgueado::PeiTriplet => "pei_1",
            Rasgueado::PeiAnapaest => "pei_2",
            Rasgueado::PaiTriplet => "pai_1",
            Rasgueado::PaiAnapaest => "pai_2",
            Rasgueado::AmiTriplet => "ami_1",
            Rasgueado::AmiAnapaest => "ami_2",
            Rasgueado::Ppp => "ppp_1",
            Rasgueado::Amii => "amii_1",
            Rasgueado::Amip => "amip_1",
            Rasgueado::Eami => "eami_1",
            Rasgueado::Eamii => "eamii_1",
            Rasgueado::Peami => "peami_1",
        })
    }

    /// The name in commands: the fingers, and the rhythm where there are two.
    pub fn name(self) -> &'static str {
        match self {
            Rasgueado::Plain => "plain",
            Rasgueado::Ii => "ii",
            Rasgueado::Mi => "mi",
            Rasgueado::MiiTriplet => "mii_triplet",
            Rasgueado::MiiAnapaest => "mii_anapaest",
            Rasgueado::PmpTriplet => "pmp_triplet",
            Rasgueado::PmpAnapaest => "pmp_anapaest",
            Rasgueado::PeiTriplet => "pei_triplet",
            Rasgueado::PeiAnapaest => "pei_anapaest",
            Rasgueado::PaiTriplet => "pai_triplet",
            Rasgueado::PaiAnapaest => "pai_anapaest",
            Rasgueado::AmiTriplet => "ami_triplet",
            Rasgueado::AmiAnapaest => "ami_anapaest",
            Rasgueado::Ppp => "ppp",
            Rasgueado::Amii => "amii",
            Rasgueado::Amip => "amip",
            Rasgueado::Eami => "eami",
            Rasgueado::Eamii => "eamii",
            Rasgueado::Peami => "peami",
        }
    }

    /// The name shown: `ami (triplet)`.
    pub fn label(self) -> String {
        match self.name().split_once('_') {
            Some((fingers, rhythm)) => format!("{fingers} ({rhythm})"),
            None => self.name().to_owned(),
        }
    }

    /// The pattern called `name` (as [`Rasgueado::name`] or Guitar Pro has it). The fingers
    /// alone name the triplet where there are two rhythms.
    pub fn from_name(name: &str) -> Option<Rasgueado> {
        let name = name.trim().to_lowercase();
        if name == Rasgueado::Plain.name() {
            return Some(Rasgueado::Plain);
        }
        Rasgueado::PATTERNS.into_iter().find(|pattern| {
            pattern.name() == name
                || pattern.stored() == Some(name.as_str())
                || pattern.name().strip_suffix("_triplet") == Some(name.as_str())
        })
    }

    /// The number written over its rhythm in a bracket, with how many strokes it is over.
    pub fn bracket(self) -> Option<(u8, usize)> {
        match self {
            Rasgueado::MiiTriplet
            | Rasgueado::PmpTriplet
            | Rasgueado::PeiTriplet
            | Rasgueado::PaiTriplet
            | Rasgueado::AmiTriplet
            | Rasgueado::Amii
            | Rasgueado::Amip => Some((3, 3)),
            Rasgueado::Eamii | Rasgueado::Peami => Some((5, 5)),
            _ => None,
        }
    }

    /// Its strokes in order; none for a plain one. A stroke towards the high strings goes
    /// [`StrokeDirection::Down`], as the hand does.
    pub fn strokes(self) -> &'static [RasgueadoStroke] {
        match self {
            Rasgueado::Plain => &[],
            Rasgueado::Ii => const { &[stroke('i', Down, 1), stroke('i', Up, 1)] },
            Rasgueado::Mi => const { &[stroke('m', Down, 1), stroke('i', Down, 1)] },
            Rasgueado::MiiTriplet => {
                const {
                    &[
                        stroke('m', Down, 1),
                        stroke('i', Down, 1),
                        stroke('i', Up, 1),
                    ]
                }
            }
            Rasgueado::MiiAnapaest => {
                const {
                    &[
                        stroke('m', Down, 1),
                        stroke('i', Down, 1),
                        stroke('i', Up, 2),
                    ]
                }
            }
            Rasgueado::PmpTriplet => {
                const {
                    &[
                        stroke('p', Up, 1),
                        stroke('m', Down, 1),
                        stroke('p', Down, 1),
                    ]
                }
            }
            Rasgueado::PmpAnapaest => {
                const {
                    &[
                        stroke('p', Up, 1),
                        stroke('m', Down, 1),
                        stroke('p', Down, 2),
                    ]
                }
            }
            Rasgueado::PeiTriplet => {
                const {
                    &[
                        stroke('p', Up, 1),
                        stroke('e', Down, 1),
                        stroke('i', Down, 1),
                    ]
                }
            }
            Rasgueado::PeiAnapaest => {
                const {
                    &[
                        stroke('p', Up, 1),
                        stroke('e', Down, 1),
                        stroke('i', Down, 2),
                    ]
                }
            }
            Rasgueado::PaiTriplet => {
                const {
                    &[
                        stroke('p', Up, 1),
                        stroke('a', Down, 1),
                        stroke('i', Down, 1),
                    ]
                }
            }
            Rasgueado::PaiAnapaest => {
                const {
                    &[
                        stroke('p', Up, 1),
                        stroke('a', Down, 1),
                        stroke('i', Down, 2),
                    ]
                }
            }
            Rasgueado::AmiTriplet => {
                const {
                    &[
                        stroke('a', Down, 1),
                        stroke('m', Down, 1),
                        stroke('i', Down, 1),
                    ]
                }
            }
            Rasgueado::AmiAnapaest => {
                const {
                    &[
                        stroke('a', Down, 1),
                        stroke('m', Down, 1),
                        stroke('i', Down, 2),
                    ]
                }
            }
            Rasgueado::Ppp => {
                const {
                    &[
                        RasgueadoStroke {
                            finger: 'p',
                            direction: None,
                            share: 1,
                        },
                        stroke('p', Down, 1),
                        stroke('p', Up, 2),
                    ]
                }
            }
            Rasgueado::Amii => {
                const {
                    &[
                        stroke('a', Down, 1),
                        stroke('m', Down, 1),
                        stroke('i', Down, 1),
                        stroke('i', Up, 3),
                    ]
                }
            }
            Rasgueado::Amip => {
                const {
                    &[
                        stroke('a', Down, 1),
                        stroke('m', Down, 1),
                        stroke('i', Down, 1),
                        stroke('p', Up, 3),
                    ]
                }
            }
            Rasgueado::Eami => {
                const {
                    &[
                        stroke('e', Down, 1),
                        stroke('a', Down, 1),
                        stroke('m', Down, 1),
                        stroke('i', Down, 1),
                    ]
                }
            }
            Rasgueado::Eamii => {
                const {
                    &[
                        stroke('e', Down, 1),
                        stroke('a', Down, 1),
                        stroke('m', Down, 1),
                        stroke('i', Down, 1),
                        stroke('i', Up, 1),
                    ]
                }
            }
            Rasgueado::Peami => {
                const {
                    &[
                        stroke('p', Down, 1),
                        stroke('e', Down, 1),
                        stroke('a', Down, 1),
                        stroke('m', Down, 1),
                        stroke('i', Up, 1),
                    ]
                }
            }
        }
    }

    pub(crate) fn to_gp(pattern: Option<Rasgueado>, beat: &mut Beat) {
        beat.effect.has_rasgueado = pattern.is_some();
        beat.kept.rasgueado = pattern.and_then(Rasgueado::stored).map(str::to_owned);
    }
}

impl BeatView<'_> {
    /// How the chord is rolled as a rasgueado, if it is. A pattern this version does not know
    /// counts as [`Rasgueado::Plain`].
    pub fn rasgueado(&self) -> Option<Rasgueado> {
        self.inner.effect.has_rasgueado.then(|| {
            let stored = self.inner.kept.rasgueado.as_deref();
            stored
                .and_then(Rasgueado::from_name)
                .unwrap_or(Rasgueado::Plain)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pattern_has_its_fingers_and_is_found_by_its_names() {
        for pattern in Rasgueado::PATTERNS {
            let fingers: String = pattern.strokes().iter().map(|s| s.finger).collect();
            let name = pattern.name();
            assert_eq!(name.split('_').next(), Some(fingers.as_str()));
            assert_eq!(Rasgueado::from_name(name), Some(pattern));
            assert_eq!(
                Rasgueado::from_name(pattern.stored().unwrap()),
                Some(pattern)
            );
        }
        assert_eq!(Rasgueado::from_name("ami"), Some(Rasgueado::AmiTriplet));
        assert_eq!(Rasgueado::AmiTriplet.label(), "ami (triplet)");
        assert_eq!(Rasgueado::from_name("iii"), None);
    }
}
