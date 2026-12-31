//! No key text is retained. Geometry is presentation and never target identity.
#[derive(Clone, Debug)]
pub struct DoubleControl {
    key: u32,
    down_at: Option<f64>,
    up_at: Option<f64>,
    repeated: bool,
}
impl DoubleControl {
    pub fn new(key: u32) -> Self {
        Self {
            key,
            down_at: None,
            up_at: None,
            repeated: false,
        }
    }
    pub fn reset(&mut self) {
        self.down_at = None;
        self.up_at = None;
        self.repeated = false;
    }
    pub fn feed(&mut self, key: u32, down: bool, timestamp: f64) -> bool {
        if key != self.key || !timestamp.is_finite() {
            self.reset();
            return false;
        }
        if down {
            if self.down_at.is_some() {
                self.repeated = true;
            } else {
                self.down_at = Some(timestamp);
            }
            return false;
        }
        if self.repeated
            || self
                .down_at
                .is_none_or(|t| !(0.0..=0.25).contains(&(timestamp - t)))
        {
            self.reset();
            return false;
        }
        self.down_at = None;
        if self
            .up_at
            .is_some_and(|t| (0.0..=0.4).contains(&(timestamp - t)))
        {
            self.reset();
            return true;
        }
        self.up_at = Some(timestamp);
        false
    }
}
#[derive(Clone, Debug)]
pub struct Target {
    pub window: usize,
    pub process: u32,
    pub runtime_id: Vec<i32>,
    pub activity: u64,
    pub anchor: Option<Rect>,
}
impl PartialEq for Target {
    fn eq(&self, other: &Self) -> bool {
        (self.window, self.process, &self.runtime_id, self.activity)
            == (
                other.window,
                other.process,
                &other.runtime_id,
                other.activity,
            )
    }
}
impl Eq for Target {}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestState {
    Recording,
    Finishing,
}
pub struct Request {
    pub identifier: String,
    pub target: Target,
    pub state: RequestState,
    consumed: bool,
}
impl Request {
    pub fn new(identifier: String, target: Target) -> Self {
        Self {
            identifier,
            target,
            state: RequestState::Recording,
            consumed: false,
        }
    }
    pub fn consume(&mut self, identifier: &str, target: Option<&Target>) -> bool {
        if self.consumed
            || self.state != RequestState::Finishing
            || identifier != self.identifier
            || target != Some(&self.target)
        {
            return false;
        }
        self.consumed = true;
        true
    }
}
pub fn editable(
    control_type: Option<i32>,
    password: Option<bool>,
    focused: Option<bool>,
    enabled: Option<bool>,
) -> bool {
    matches!(control_type, Some(50004 | 50030))
        && password == Some(false)
        && focused == Some(true)
        && enabled == Some(true)
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Rect {
    pub fn valid(self) -> bool {
        [self.x, self.y, self.width, self.height]
            .iter()
            .all(|x| x.is_finite())
            && self.width >= 0.0
            && self.height > 0.0
    }
}
pub fn indicator_position(rect: Rect, area: Rect, width: f64, height: f64, gap: f64) -> (i32, i32) {
    let px = rect.x + if rect.width > 4.0 * gap { gap } else { 0.0 } - width / 2.0;
    let py = if rect.y + rect.height + gap + height > area.y + area.height - gap {
        rect.y - height - gap
    } else {
        rect.y + rect.height + gap
    };
    (
        (px.min(area.x + area.width - width - gap).max(area.x + gap)).round() as i32,
        (py.min(area.y + area.height - height - gap)
            .max(area.y + gap))
        .round() as i32,
    )
}
pub fn snapshot_valid(
    target: &Target,
    age: std::time::Duration,
    activity: u64,
    foreground: usize,
) -> bool {
    age <= std::time::Duration::from_millis(300)
        && target.activity == activity
        && target.window == foreground
}
