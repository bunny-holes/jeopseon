//! A gesture as it happens, and the one that may still need cancelling.

/// The lifetime of a continuous gesture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Phase {
    /// The fingers started the gesture.
    Began,
    /// The fingers moved.
    Changed,
    /// The fingers lifted. Settle with the final motion.
    Ended,
    /// Stop without committing the gesture.
    Cancelled,
}

/// The motion the system recognized after applying the user's trackpad settings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SystemMotion {
    /// Positive towards the desktop on the right (fingers moving left).
    Horizontal,
    /// Positive up, towards the overview of windows.
    Vertical,
    /// Positive spreading out to show the desktop, negative pinching in.
    Pinch,
}

/// One step of a trackpad gesture. Forward every step in order, including cancellation.
/// One continuous gesture may be open at a time. Smart zoom stands alone.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Gesture {
    /// A system swipe or pinch. Motion is cumulative, including on release.
    System {
        /// Which motion, and which way is positive.
        motion: SystemMotion,
        /// Where in the gesture this step falls.
        phase: Phase,
        /// Signed travel from the start, in transitions (one is a full transition).
        progress: f64,
        /// Signed release speed in transitions per second, zero when unknown.
        velocity: f64,
    },
    /// A pinch in the app at the pointer.
    Magnify {
        /// Where in the gesture this step falls.
        phase: Phase,
        /// Fractional change since the previous step. Positive 0.1 enlarges by ten percent.
        delta: f64,
    },
    /// A rotation in the app at the pointer.
    Rotate {
        /// Where in the gesture this step falls.
        phase: Phase,
        /// Degrees since the previous step, positive counterclockwise.
        degrees: f64,
    },
    /// A single request for the app to zoom intelligently at the pointer.
    SmartZoom,
}

impl Gesture {
    pub(super) fn phase(self) -> Option<Phase> {
        match self {
            Self::System { phase, .. }
            | Self::Magnify { phase, .. }
            | Self::Rotate { phase, .. } => Some(phase),
            Self::SmartZoom => None,
        }
    }

    pub(super) fn valid(self) -> bool {
        match self {
            Self::System {
                progress, velocity, ..
            } => progress.abs() <= 8.0 && velocity.abs() <= 100.0,
            Self::Magnify { delta, .. } => delta > -1.0 && delta <= 4.0,
            Self::Rotate { degrees, .. } => degrees.abs() <= 180.0,
            Self::SmartZoom => true,
        }
    }

    fn cancellation(self) -> Self {
        let phase = Phase::Cancelled;
        match self {
            Self::System {
                motion, progress, ..
            } => Self::System {
                motion,
                phase,
                progress,
                velocity: 0.0,
            },
            Self::Magnify { .. } => Self::Magnify { phase, delta: 0.0 },
            Self::Rotate { .. } => Self::Rotate {
                phase,
                degrees: 0.0,
            },
            Self::SmartZoom => Self::SmartZoom,
        }
    }
}

/// Each stage tracks its own beginnings. A queue can refuse one, and so can the OS.
#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Open(Option<Gesture>);

impl Open {
    pub(super) fn accept(&mut self, step: Gesture) -> bool {
        let Some(phase) = step.phase() else {
            return self.0.is_none();
        };
        if phase == Phase::Began {
            if self.0.is_some() {
                return false;
            }
        } else {
            let same = match (self.0, step) {
                (Some(Gesture::System { motion, .. }), Gesture::System { motion: next, .. }) => {
                    motion == next
                }
                (Some(Gesture::Magnify { .. }), Gesture::Magnify { .. })
                | (Some(Gesture::Rotate { .. }), Gesture::Rotate { .. }) => true,
                _ => false,
            };
            if !same {
                return false;
            }
        }
        self.0 = matches!(phase, Phase::Began | Phase::Changed).then_some(step);
        true
    }

    pub(super) fn cancel(&mut self) -> Option<Gesture> {
        self.0.take().map(Gesture::cancellation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_or_finish_needs_its_own_beginning() {
        let mut open = Open::default();
        let rotate = |phase| Gesture::Rotate {
            phase,
            degrees: -2.0,
        };
        assert!(!open.accept(rotate(Phase::Changed)));
        assert!(!open.accept(rotate(Phase::Ended)));
        assert!(open.accept(rotate(Phase::Began)));
        assert!(!open.accept(rotate(Phase::Began)));
        assert!(!open.accept(Gesture::Magnify {
            phase: Phase::Ended,
            delta: 0.0
        }));
        assert!(open.accept(rotate(Phase::Changed)));
        assert_eq!(
            open.cancel(),
            Some(Gesture::Rotate {
                phase: Phase::Cancelled,
                degrees: 0.0
            })
        );
        assert_eq!(open.cancel(), None);
        assert!(open.accept(Gesture::SmartZoom));
        assert!(open.accept(Gesture::SmartZoom));
    }

    #[test]
    fn every_amount_is_bounded() {
        let phase = Phase::Changed;
        let system = |progress, velocity| Gesture::System {
            phase,
            motion: SystemMotion::Pinch,
            progress,
            velocity,
        };
        for n in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -181.0, 181.0] {
            assert!(!system(n, 0.0).valid());
            assert!(!system(0.0, n).valid());
            assert!(!Gesture::Magnify { phase, delta: n }.valid());
            assert!(!Gesture::Rotate { phase, degrees: n }.valid());
        }
        assert!(!Gesture::Magnify { phase, delta: -1.0 }.valid());
        assert!(system(-1.5, 2.5).valid());
    }
}
