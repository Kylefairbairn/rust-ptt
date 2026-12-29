//! Local push-to-talk state, independent of input handling and transport.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PttState {
    #[default]
    Idle,
    Transmitting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PttEvent {
    Press,
    Release,
}

#[derive(Debug, Default)]
pub struct PushToTalk {
    state: PttState,
}

impl PushToTalk {
    pub fn state(&self) -> PttState {
        self.state
    }

    pub fn can_send(&self) -> bool {
        self.state == PttState::Transmitting
    }

    /// Applies an event and returns the new state.
    /// A repeated press or release is rejected and leaves the state unchanged.
    pub fn handle(&mut self, event: PttEvent) -> Result<PttState, &'static str> {
        self.state = match (self.state, event) {
            (PttState::Idle, PttEvent::Press) => PttState::Transmitting,
            (PttState::Transmitting, PttEvent::Release) => PttState::Idle,
            (PttState::Transmitting, PttEvent::Press) => return Err("already transmitting"),
            (PttState::Idle, PttEvent::Release) => return Err("already idle"),
        };
        Ok(self.state)
    }
}

#[cfg(test)]
mod tests {
    use super::{PttEvent, PttState, PushToTalk};

    #[test]
    fn starts_idle() {
        let ptt = PushToTalk::default();
        assert_eq!(ptt.state(), PttState::Idle);
        assert!(!ptt.can_send());
    }

    #[test]
    fn press_starts_transmitting() {
        let mut ptt = PushToTalk::default();
        assert_eq!(ptt.handle(PttEvent::Press), Ok(PttState::Transmitting));
        assert_eq!(ptt.state(), PttState::Transmitting);
        assert!(ptt.can_send());
    }

    #[test]
    fn release_returns_to_idle() {
        let mut ptt = PushToTalk::default();
        ptt.handle(PttEvent::Press).unwrap();
        assert_eq!(ptt.handle(PttEvent::Release), Ok(PttState::Idle));
        assert_eq!(ptt.state(), PttState::Idle);
        assert!(!ptt.can_send());
    }

    #[test]
    fn repeated_press_is_rejected() {
        let mut ptt = PushToTalk::default();
        ptt.handle(PttEvent::Press).unwrap();
        assert!(ptt.handle(PttEvent::Press).is_err());
        assert_eq!(ptt.state(), PttState::Transmitting);
        assert_eq!(ptt.handle(PttEvent::Release), Ok(PttState::Idle));
    }

    #[test]
    fn release_while_idle_is_rejected() {
        let mut ptt = PushToTalk::default();
        assert!(ptt.handle(PttEvent::Release).is_err());
        assert_eq!(ptt.state(), PttState::Idle);
        assert_eq!(ptt.handle(PttEvent::Press), Ok(PttState::Transmitting));
    }
}
