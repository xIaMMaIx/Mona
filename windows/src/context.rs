//! Turns the pointer's shape and the control below it into one interest.
use crate::pose::Interest;

#[derive(Clone, Debug)]
pub struct PointerContext { app_until: f64, held: Option<Interest>, pub current: Interest }
impl Default for PointerContext {
    fn default() -> Self { PointerContext { app_until: f64::NEG_INFINITY, held: None, current: Interest::Plain } }
}

/// A drag badge or precision cursor describes the user's current task more
/// accurately than whatever is underneath it. A link is the weakest hint.
fn interpret(cursor: Interest, control: Interest) -> Interest {
    use Interest::*;
    if !matches!(cursor, Plain | Link) { cursor } else if control != Plain { control } else { cursor }
}

impl PointerContext {
    pub fn activated(&mut self, now: f64) { self.app_until = now + 0.86 }

    pub fn sample(&mut self, cursor: Interest, control: Interest, now: f64, buttons: u32) -> Interest {
        use Interest::*;
        let observed = interpret(cursor, control);
        if observed != Plain { self.app_until = f64::NEG_INFINITY }
        if buttons == 0 { self.held = None }
        else if observed.quiet() && matches!(self.held, None | Some(Grab | Copy | Forbidden)) {
            // Keep a selection quiet all the way to mouse-up, even when the
            // cursor leaves its text field and changes back to an arrow.
            self.held = Some(observed);
        }
        self.current = self.held.unwrap_or(if observed == Plain && now < self.app_until { App } else { observed });
        self.current
    }
}

#[test]
fn a_selection_stays_quiet_until_release() {
    use Interest::*;
    let mut c = PointerContext::default();
    assert_eq!(c.sample(Text, Plain, 1.0, 1), Text);
    assert_eq!(c.sample(Plain, Plain, 1.1, 1), Text);
    assert_eq!(c.sample(Plain, Plain, 1.2, 0), Plain);
    c.activated(2.0);
    assert_eq!(c.sample(Plain, Plain, 2.5, 0), App);
    assert_eq!(c.sample(Plain, Plain, 2.9, 0), Plain);
    assert_eq!(c.sample(Link, Close, 3.0, 0), Close);
}
