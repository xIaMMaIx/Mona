//! Preferences, kept as plain text in mona.ini beside the program.
use crate::geom::bound;
use crate::motion::AUTOMATIC_NAP;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub size: f64,
    pub nap: f64,
    pub enabled: bool,
    pub voice: bool,
    pub cursor_reactions: bool,
    pub control_reactions: bool,
    pub auto_rest: bool,
    pub bed_on_left: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { size: 78.0, nap: AUTOMATIC_NAP, enabled: true, voice: true, cursor_reactions: true,
                   control_reactions: false, auto_rest: true, bed_on_left: false }
    }
}

impl Settings {
    pub fn file() -> Option<PathBuf> { Some(std::env::current_exe().ok()?.with_file_name("mona.ini")) }
    pub fn load() -> Settings {
        Self::file().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(Settings::default, |s| Self::parse(&s))
    }
    pub fn save(&self) -> std::io::Result<()> {
        Self::file().map_or(Ok(()), |f| std::fs::write(f, self.text()))
    }

    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let value = value.trim();
            let number = value.parse::<f64>().ok().filter(|v| v.is_finite());
            let flag = |slot: &mut bool| if let Ok(v) = value.parse() { *slot = v };
            match key.trim() {
                "size" => if let Some(v) = number { s.size = bound(v, 42.0, 128.0) },
                "nap" => if let Some(v) = number { s.nap = if v < 0.0 { AUTOMATIC_NAP } else { v } },
                "enabled" => flag(&mut s.enabled),
                "voice" => flag(&mut s.voice),
                "cursor_reactions" => flag(&mut s.cursor_reactions),
                "control_reactions" => flag(&mut s.control_reactions),
                "auto_rest" => flag(&mut s.auto_rest),
                "bed_on_left" => flag(&mut s.bed_on_left),
                _ => {}
            }
        }
        s
    }
    pub fn text(&self) -> String {
        format!("size={}\nnap={}\nenabled={}\nvoice={}\ncursor_reactions={}\ncontrol_reactions={}\nauto_rest={}\nbed_on_left={}\n",
                self.size, self.nap, self.enabled, self.voice, self.cursor_reactions, self.control_reactions, self.auto_rest, self.bed_on_left)
    }
}

#[test]
fn settings_survive_a_round_trip_and_bad_input() {
    let s = Settings { size: 96.0, nap: 30.0, voice: false, bed_on_left: true, ..Default::default() };
    assert_eq!(Settings::parse(&s.text()), s);
    assert_eq!(Settings::parse("size=9999\nnap=NaN\nvoice=perhaps\njunk"), Settings { size: 128.0, ..Default::default() });
}
