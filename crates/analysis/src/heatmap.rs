//! Counts how often something happened in each square of the map.

use crate::model::*;
use serde::Serialize;
use std::collections::BTreeMap;

/// Width of a square in units. A player is 32 wide.
pub const CELL: f32 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// Seconds alive during rounds.
    Time,
    /// Where the player stood when killing someone.
    Kills,
    Deaths,
    /// Where grenades went off.
    Utility,
}

/// One blue from "little" to "much". Strong means dark on a light page and light on
/// a dark one, so the brightness alone is enough to read it.
const COLORS: [(&str, &str); 7] = [
    ("#9dc8f7", "#0f4a96"),
    ("#6aabf1", "#1b64be"),
    ("#519ced", "#257de0"),
    ("#338ced", "#519ced"),
    ("#2370cd", "#84b9f3"),
    ("#1757ac", "#b6d5f8"),
    ("#0e3d7e", "#ffffff"),
];

/// Column and row of a square. The height is left out, so on maps with two floors
/// (Nuke, Vertigo) both are in the same picture.
pub type Cell = (i32, i32);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Heatmap {
    /// Everywhere that anyone has been. Drawn as the shape of the map, because
    /// the demo has no picture of it.
    pub floor: BTreeMap<Cell, ()>,
    pub cells: BTreeMap<Cell, f32>,
}

/// The engine has no space beyond this in any direction. A damaged demo can have
/// positions that are further out.
const WORLD: f32 = 16384.0;

fn cell(pos: Vec3) -> Option<Cell> {
    let inside = pos[0].abs() <= WORLD && pos[1].abs() <= WORLD;
    inside.then(|| ((pos[0] / CELL).floor() as i32, (pos[1] / CELL).floor() as i32))
}

impl Heatmap {
    fn count(&mut self, pos: Vec3, amount: f32) {
        if let Some(cell) = cell(pos) {
            *self.cells.entry(cell).or_default() += amount;
        }
    }

    /// Adds a match. It has to be on the same map.
    pub fn add(&mut self, m: &Match, player: PlayerId, what: What, side: Option<Side>) {
        let rows = m.ticks.iter().flat_map(|rows| rows.iter().step_by(8));
        self.floor.extend(rows.filter_map(|t| Some((cell(t.pos)?, ()))));
        let fits = |round: usize, tick: i32| {
            let r = &m.rounds[round];
            tick <= r.end_tick
                && r.side(player).is_some_and(|s| side.is_none_or(|wanted| wanted == s))
        };
        match what {
            What::Time => {
                for (_, r) in m.rounds.iter().enumerate().filter(|(i, r)| fits(*i, r.end_tick)) {
                    for t in m.span(player, r.freeze_end_tick, r.end_tick + 1) {
                        self.count(t.pos, m.seconds(1));
                    }
                }
            }
            What::Kills | What::Deaths => {
                for k in m
                    .kills
                    .iter()
                    .filter(|k| fits(k.round, k.tick) && m.rounds[k.round].in_play(k.tick))
                {
                    let mine = match what {
                        What::Deaths => k.victim == player,
                        _ => k.attacker == Some(player) && !k.friendly,
                    };
                    if let Some(t) = m.before(player, k.tick + 1).filter(|_| mine) {
                        self.count(t.pos, 1.0);
                    }
                }
            }
            What::Utility => {
                for g in m.grenades.iter().filter(|g| g.player == player) {
                    if let Some(pos) = g.effect_pos.filter(|_| fits(g.round, g.throw_tick)) {
                        self.count(pos, 1.0);
                    }
                }
            }
        }
    }

    pub fn merge(&mut self, other: Heatmap) {
        self.floor.extend(other.floor);
        for (c, amount) in other.cells {
            *self.cells.entry(c).or_default() += amount;
        }
    }

    /// Everything in the picture added up: seconds, kills, deaths or grenades.
    pub fn total(&self) -> f32 {
        self.cells.values().sum()
    }

    /// The amount in the darkest square.
    pub fn most(&self) -> f32 {
        self.cells.values().copied().fold(0.0, f32::max)
    }

    /// Smallest and largest column and row, or None if there is nothing.
    pub fn bounds(&self) -> Option<(Cell, Cell)> {
        let all = || self.floor.keys().chain(self.cells.keys());
        let columns = (all().map(|c| c.0).min()?, all().map(|c| c.0).max()?);
        let rows = (all().map(|c| c.1).min()?, all().map(|c| c.1).max()?);
        Some(((columns.0, rows.0), (columns.1, rows.1)))
    }

    /// The picture as SVG, north at the top as in the game's radar.
    pub fn svg(&self, title: &str) -> String {
        const SIZE: i32 = 8;
        const TOP: i32 = 30;
        let Some((low, high)) = self.bounds() else { return String::new() };
        let top = if title.is_empty() { 0 } else { TOP };
        let width = (high.0 - low.0 + 1) * SIZE;
        let height = (high.1 - low.1 + 1) * SIZE + top;
        let at = |c: &Cell| ((c.0 - low.0) * SIZE, (high.1 - c.1) * SIZE + top);
        let rules = |colors: &mut dyn Iterator<Item = &'static str>| -> String {
            colors.enumerate().map(|(i, c)| format!(".heat{i}{{fill:{c}}}")).collect()
        };
        let mut out = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" \
             font-family=\"sans-serif\">\n<style>.back{{fill:#fff}}.floor{{fill:#dededb}}\
             .title{{fill:#191919}}{}@media(prefers-color-scheme:dark){{.back{{fill:#191919}}\
             .floor{{fill:#343434}}.title{{fill:#efefef}}{}}}</style>\n\
             <rect class=\"back\" width=\"100%\" height=\"100%\"/>\n",
            rules(&mut COLORS.iter().map(|c| c.0)),
            rules(&mut COLORS.iter().map(|c| c.1)),
        );
        if !title.is_empty() {
            let title = escape(title);
            out += &format!(
                "<text class=\"title\" x=\"8\" y=\"20\" font-size=\"14\">{title}</text>\n"
            );
        }
        // One path for the whole floor keeps the file small.
        out += "<path class=\"floor\" d=\"";
        for c in self.floor.keys() {
            let (x, y) = at(c);
            out += &format!("M{x} {y}h{SIZE}v{SIZE}h-{SIZE}z");
        }
        out += "\"/>\n";
        let most = self.most();
        for (c, &amount) in &self.cells {
            let (x, y) = at(c);
            // The root, or else one camping spot makes everything else invisible.
            let color = ((amount / most).sqrt() * (COLORS.len() - 1) as f32).round() as usize;
            out += &format!(
                "<rect x=\"{x}\" y=\"{y}\" width=\"{SIZE}\" height=\"{SIZE}\" class=\"heat{color}\">\
                 <title>{amount:.1}</title></rect>\n"
            );
        }
        out + "</svg>\n"
    }
}

/// Player names can have anything in them.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\'' => out += "&#39;",
            // Not allowed in XML at all.
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Builder;

    fn example() -> Match {
        let mut b = Builder::new(&[Side::T, Side::Ct]);
        b.round(Side::Ct).kill(10.0, 1, 0);
        b.build_with(|p, t| t.pos = if p == 0 { [100.0, -10.0, 0.0] } else { [640.0, 0.0, 0.0] })
    }

    #[test]
    fn counts_in_the_right_squares() {
        let m = example();
        let map = |player, what, side| {
            let mut h = Heatmap::default();
            h.add(&m, player, what, side);
            h.cells.into_iter().collect::<Vec<_>>()
        };
        // Below zero has to round down, not to zero.
        assert_eq!(map(0, What::Deaths, None), [((1, -1), 1.0)]);
        assert_eq!(map(0, What::Time, None), [((1, -1), 10.0)]);
        let mut time = Heatmap::default();
        time.add(&m, 0, What::Time, None);
        assert_eq!(time.total(), 10.0);
        assert_eq!(map(1, What::Kills, None), [((10, 0), 1.0)]);
        assert_eq!(map(1, What::Kills, Some(Side::T)), []);
        assert_eq!(map(1, What::Deaths, None), []);
    }

    #[test]
    fn positions_outside_of_the_world_are_left_out() {
        assert_eq!(cell([-16384.0, 16384.0, 0.0]), Some((-256, 256)));
        for x in [16385.0, -1e30, f32::INFINITY, f32::NAN] {
            assert_eq!(cell([x, 0.0, 0.0]), None);
            assert_eq!(cell([0.0, x, 0.0]), None);
        }
    }

    #[test]
    fn picture() {
        let mut h = Heatmap::default();
        assert_eq!(h.svg("nothing"), "");
        h.add(&example(), 0, What::Deaths, None);
        let svg = h.svg("<b>\"x\"");
        assert!(svg.contains("&lt;b&gt;&quot;x&quot;") && !svg.contains("<b>"));
        // The hottest square, one column and row from the corner.
        assert!(
            svg.contains("<rect x=\"0\" y=\"38\" width=\"8\" height=\"8\" class=\"heat6\">"),
            "{svg}"
        );
    }
}
