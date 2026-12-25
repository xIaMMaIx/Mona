//! Clips, reactions, tricks, and the description of one rendered frame.
use crate::geom::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Pose {
    // Same order as the action constants in cat.hlsl.
    Idle, Walk, Run, Sniff, Left, Right, Both, Yarn, Roll, Sleep, Stretch, Meow,
    Dizzy, Sit, Purr, Lie, Creep, Trot, Sprint, Brake, Pivot, Groom, Loading, Wake,
}
use Pose::*;

impl Pose {
    pub const ALL: [Pose; 24] = [
        Idle, Walk, Run, Sniff, Left, Right, Both, Yarn, Roll, Sleep, Stretch, Meow, Dizzy, Sit,
        Purr, Lie, Creep, Trot, Sprint, Brake, Pivot, Groom, Loading, Wake,
    ];
    pub const GROOM_YAW: f64 = 0.21;

    pub fn rig_id(self) -> f32 {
        self as u8 as f32
    }
    pub fn is_gait(self) -> bool {
        matches!(self, Creep | Walk | Trot | Run | Sprint)
    }
    pub fn paw(self) -> bool {
        matches!(self, Left | Right | Both)
    }
    pub fn at_rest(self) -> bool {
        matches!(self, Sit | Groom | Lie | Sleep)
    }
    /// Length of the clip in seconds, and whether it loops.
    pub fn clip(self) -> (f64, bool) {
        match self {
            Creep => (1.32, true),
            Trot => (0.55, true),
            Sprint => (0.32, true),
            Brake => (0.32, false),
            Pivot => (0.27, false),
            Groom => (9.6, false),
            Idle | Sit => (4.0, true),
            Loading => (3.2, true),
            Wake => (2.8, false),
            Walk | Yarn => (0.72, true),
            Run => (0.44, true),
            Sniff => (1.05, false),
            Left | Right => (0.42, false),
            Both => (0.52, false),
            Roll => (0.64, true),
            Sleep => (3.6, true),
            Stretch => (2.8, true),
            Meow => (1.1, false),
            Dizzy => (3.6, false),
            Purr => (2.6, false),
            Lie => (2.1, false),
        }
    }
    pub fn seconds(self) -> f64 {
        self.clip().0
    }
    pub fn progress(self, seconds: f64) -> f64 {
        let (length, looping) = self.clip();
        let x = seconds.max(0.0) / length;
        if looping { x % 1.0 } else { x.min(1.0) }
    }
}

/// What the pointer is over. The input never selects a pose directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Interest {
    #[default]
    Plain,
    Text, Link, Help, Crosshair, Palm, Grab, Resize, Forbidden, Copy,
    Close, Minimize, Zoom, Menu, Dock, Button, Icon, App,
}
impl Interest {
    pub fn quiet(self) -> bool {
        use Interest::*;
        matches!(self, Text | Crosshair | Grab | Resize | Forbidden | Copy | Close | Minimize | Zoom | Menu)
    }
    pub fn pose(self) -> Pose {
        use Interest as I;
        match self {
            I::Text | I::Menu | I::Help | I::Crosshair | I::App => Sit,
            I::Icon | I::Link => Sniff,
            I::Palm => Purr,
            I::Grab | I::Close | I::Forbidden => Brake,
            I::Resize => Stretch,
            I::Minimize => Lie,
            I::Zoom | I::Copy => Both,
            I::Button => Right,
            I::Dock => Left,
            I::Plain => Idle,
        }
    }
    pub fn duration(self) -> f64 {
        use Interest as I;
        match self {
            I::Text | I::Crosshair | I::Menu => 1.65,
            I::Help | I::Minimize => 1.32,
            I::App => 0.90,
            I::Grab | I::Forbidden | I::Close => 0.62,
            _ => self.pose().seconds(),
        }
    }
}

/// Raw values are the rig's gesture channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Trick {
    #[default]
    None, Knead, Peek, CatchAir, Dance, Hug, Bounce, Flop,
}
impl Trick {
    pub const ALL: [Trick; 7] =
        [Trick::Knead, Trick::Peek, Trick::CatchAir, Trick::Dance, Trick::Hug, Trick::Bounce, Trick::Flop];
    pub fn duration(self) -> f64 {
        match self {
            Trick::None => 0.0,
            Trick::Knead | Trick::Flop => 1.55,
            Trick::Peek => 1.45,
            Trick::CatchAir => 1.05,
            Trick::Dance => 1.65,
            Trick::Hug => 1.50,
            Trick::Bounce => 0.78,
        }
    }
    pub fn base(self) -> Pose {
        match self {
            Trick::Peek | Trick::CatchAir | Trick::Hug | Trick::Flop => Sit,
            _ => Idle,
        }
    }
}

/// Independent from the locomotion state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hunt {
    #[default]
    Tracking, Checking, Searching, Spotted, Pouncing,
}
impl Hunt {
    pub fn looking(self) -> bool {
        matches!(self, Hunt::Checking | Hunt::Searching)
    }
}

/// Independent face, posture, and ear/paw controls. Zero leaves the rig at rest.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Expression {
    pub face: V4,
    pub body: V4,
    pub detail: V4,
}
impl Expression {
    pub fn approaching(self, o: Expression, dt: f64) -> Expression {
        let f = (1.0 - (-dt / 0.080).exp()) as f32;
        Expression {
            face: self.face + (o.face - self.face) * f,
            body: self.body + (o.body - self.body) * f,
            detail: self.detail + (o.detail - self.detail) * f,
        }
    }
}

/// One layer of the pose that was actually on screen, so that an
/// interruption continues a half-finished turn, blink, or paw stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PoseSample {
    pub pose: Pose,
    pub time: f64,
    pub weight: f64,
    pub yaw: f64,
    pub spin: f64,
    pub motion: V4,
    pub look: V4,
    pub action: V4,
    pub scroll: V4,
    pub edge: f32,
    pub expression: Expression,
}
impl PoseSample {
    pub fn new(m: &Moment) -> Self {
        PoseSample {
            pose: m.pose, time: m.time, weight: m.blend, yaw: m.yaw, spin: m.spin_sign,
            motion: v4(m.stride_scale as f32, m.lift as f32, m.bank as f32, m.confusion as f32),
            look: v4(m.turn_phase as f32, m.gaze[0], m.gaze[1], m.gaze[2]),
            action: v4(m.pounce, m.trick as u8 as f32, m.trick_phase as f32, m.trick_side as f32),
            scroll: m.scroll, edge: m.edge_leap, expression: m.expression,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Moment {
    pub pose: Pose,
    pub time: f64,
    pub facing_left: bool,
    /// Radians from front (down-screen). Positive turns toward screen right.
    pub yaw: f64,
    pub source: Vec<PoseSample>,
    pub previous: Option<Pose>,
    pub previous_time: f64,
    pub blend: f64,
    pub stride_scale: f64,
    pub lift: f64,
    pub bank: f64,
    pub confusion: f64,
    pub circling: bool,
    pub spin_sign: f64,
    pub turn_phase: f64,
    pub interest: Interest,
    pub emphasis: f64,
    /// Local head yaw, pitch and roll, in radians.
    pub gaze: V3,
    /// Signed horizontal and vertical attention, paw lift, and leading side.
    pub scroll: V4,
    pub expression: Expression,
    pub touch_presence: f64,
    pub edge_leap: f32,
    pub edge_height: f64,
    pub pounce: f32,
    pub hunt: Hunt,
    pub hunt_time: f64,
    pub trick: Trick,
    pub trick_phase: f64,
    pub trick_side: f64,
}
impl Moment {
    pub fn new(pose: Pose, time: f64, yaw: f64) -> Self {
        Moment {
            pose, time, facing_left: yaw.sin() < 0.0, yaw,
            source: Vec::new(), previous: None, previous_time: 0.0, blend: 1.0,
            stride_scale: 1.0, lift: 0.0, bank: 0.0, confusion: 0.0, circling: false,
            spin_sign: 1.0, turn_phase: 0.0, interest: Interest::Plain, emphasis: 0.0,
            gaze: V3::ZERO, scroll: V4::ZERO, expression: Expression::default(),
            touch_presence: 0.0, edge_leap: -1.0, edge_height: 0.0, pounce: -1.0,
            hunt: Hunt::Tracking, hunt_time: 0.0, trick: Trick::None, trick_phase: 0.0, trick_side: 1.0,
        }
    }
}
