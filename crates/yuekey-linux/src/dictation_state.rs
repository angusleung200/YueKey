#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub context: String,
    pub generation: u32,
    pub window: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Preparing,
    Recording,
    Finishing,
    Committing,
}
impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Preparing => "preparing",
            Self::Recording => "recording",
            Self::Finishing => "finishing",
            Self::Committing => "committing",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Session {
    pub request_id: String,
    pub target: Target,
    pub state: State,
    pub consumed: bool,
}
impl Session {
    pub fn new(request_id: String, target: Target) -> Self {
        Self {
            request_id,
            target,
            state: State::Preparing,
            consumed: false,
        }
    }
    pub fn accepts(&self, request_id: &str, target: &Target) -> bool {
        !self.consumed
            && self.state == State::Finishing
            && request_id == self.request_id
            && *target == self.target
    }
    pub fn consume(&mut self, request_id: &str, target: &Target) -> bool {
        if !self.accepts(request_id, target) {
            return false;
        }
        self.consumed = true;
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn result_is_bound_to_request_field_generation_window_and_finish() {
        let target = Target {
            context: "/field/1".into(),
            generation: 8,
            window: 42,
        };
        let mut s = Session::new("request".into(), target.clone());
        assert!(!s.consume("request", &target));
        s.state = State::Finishing;
        for wrong in [
            Target {
                context: "/field/2".into(),
                ..target.clone()
            },
            Target {
                generation: 9,
                ..target.clone()
            },
            Target {
                window: 43,
                ..target.clone()
            },
        ] {
            assert!(!s.consume("request", &wrong));
        }
        assert!(!s.consume("old", &target));
        assert!(s.consume("request", &target));
        assert!(!s.consume("request", &target));
    }
    #[test]
    fn cancelled_cannot_commit() {
        let target = Target {
            context: "/field".into(),
            generation: 1,
            window: 1,
        };
        let mut s = Session::new("x".into(), target.clone());
        s.state = State::Finishing;
        s.consumed = true;
        assert!(!s.consume("x", &target));
    }
}
