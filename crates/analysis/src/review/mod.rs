//! Review of one player: what happened before each death, which rules it broke,
//! and which mistakes cost the most over many matches.
//!
//! A rule is a fixed test on numbers from the demo. It can say that something
//! happened. It can't say that another play would have won the round, so every
//! flag has a confidence and the suggestions are only options.

mod ranking;
pub mod rules;
mod timeline;

pub use ranking::{rank, Mistake};
pub use timeline::Moment;

use crate::model::*;
use crate::stats::trade_of;
use crate::winprob;
use serde::Serialize;

/// The demo command jumps to this long before the interesting tick.
const LEAD_IN: f32 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    UntradedDeath,
    FarFromTeammates,
    PeekedWhileFlashed,
    ShotWhileMoving,
    UnusedUtility,
    PoorBuy,
    RepeekedSameAngle,
}

/// How much I trust a flag to be a real mistake, not how sure I am about the
/// numbers in it. The numbers come straight from the demo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Low,
    Medium,
    High,
}

impl Confidence {
    /// How much a flag counts in the ranking.
    pub fn weight(self) -> f32 {
        match self {
            Confidence::Low => 0.4,
            Confidence::Medium => 0.7,
            Confidence::High => 1.0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Confidence::Low => "low",
            Confidence::Medium => "medium",
            Confidence::High => "high",
        }
    }
}

impl Rule {
    pub const ALL: [Rule; 7] = [
        Rule::UntradedDeath,
        Rule::FarFromTeammates,
        Rule::PeekedWhileFlashed,
        Rule::ShotWhileMoving,
        Rule::UnusedUtility,
        Rule::PoorBuy,
        Rule::RepeekedSameAngle,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Rule::UntradedDeath => "Untraded death",
            Rule::FarFromTeammates => "Too far from teammates",
            Rule::PeekedWhileFlashed => "Peeked while flashed",
            Rule::ShotWhileMoving => "Shot while moving",
            Rule::UnusedUtility => "Died with unused utility",
            Rule::PoorBuy => "Poor buy",
            Rule::RepeekedSameAngle => "Repeeked the same angle",
        }
    }

    /// Can the rule say anything about this death? Nobody can be near enough to
    /// trade if nobody is left, so such a death must not make the rate look better.
    pub fn judges(self, d: &Death) -> bool {
        let needs_teammate = matches!(self, Rule::UntradedDeath | Rule::FarFromTeammates);
        d.in_play && (!needs_teammate || (d.killer.is_some() && d.nearest_teammate.is_some()))
    }

    /// What the rate of this rule is a share of.
    pub fn out_of(self) -> &'static str {
        match self {
            Rule::UntradedDeath | Rule::FarFromTeammates => {
                "deaths in play, to an enemy, with a teammate alive"
            }
            Rule::PoorBuy => "rounds played",
            _ => "deaths in play",
        }
    }

    /// What the rule can and can't know.
    pub fn limits(self) -> &'static str {
        match self {
            Rule::UntradedDeath => {
                "The missing trade is a fact. Whose fault it was is not: a teammate \
                 may have been in place and missed."
            }
            Rule::FarFromTeammates => {
                "Distance is a straight line and ignores walls. Holding a site alone on \
                 CT or lurking on T can be the plan, so CT flags have low confidence."
            }
            Rule::PeekedWhileFlashed => {
                "The demo says how long the flash lasts, but not how white the screen was. \
                 Walking towards the enemy can also be an attempt to get to cover."
            }
            Rule::ShotWhileMoving => {
                "The inaccuracy is the game's own number for each bullet. Sometimes there is \
                 no time to stop, so it does not prove that stopping would have won the duel."
            }
            Rule::UnusedUtility => {
                "Keeping utility for later can be right. The rule only knows that it was \
                 never thrown."
            }
            Rule::PoorBuy => {
                "It compares money and equipment. It does not know what the team agreed on, \
                 or about weapons that were dropped for someone."
            }
            Rule::RepeekedSameAngle => {
                "The game updates who is spotted only every half second and I have no map \
                 geometry, so a repeek is worked out from sightings, shots, damage and movement."
            }
        }
    }
}

/// One value that a flag is based on.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Evidence {
    pub name: &'static str,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Value {
    Number(f32),
    Text(String),
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Value::Number(n) if n.abs() >= 100.0 || n.fract() == 0.0 => write!(f, "{n:.0}"),
            Value::Number(n) => write!(f, "{n:.2}"),
            Value::Text(t) => write!(f, "{t}"),
        }
    }
}

pub fn number(name: &'static str, value: impl Into<f64>) -> Evidence {
    Evidence { name, value: Value::Number(value.into() as f32) }
}

pub fn text(name: &'static str, value: impl Into<String>) -> Evidence {
    Evidence { name, value: Value::Text(value.into()) }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Flag {
    pub rule: Rule,
    pub round: i32,
    pub tick: i32,
    pub confidence: Confidence,
    pub evidence: Vec<Evidence>,
    /// Console command that jumps to shortly before it.
    pub command: String,
    pub suggestion: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Death {
    pub round: i32,
    pub tick: i32,
    pub side: Side,
    /// Seconds after the freeze time.
    pub time: f32,
    pub place: String,
    pub killer: Option<PlayerId>,
    pub killer_weapon: String,
    /// Living players just before the death, with the player.
    pub team_alive: usize,
    pub enemies_alive: usize,
    pub bomb_planted: bool,
    pub traded: bool,
    pub round_won: bool,
    /// False if it was in the freeze time or after the round was decided. The rules
    /// don't judge such a death, and it is not in any rate.
    pub in_play: bool,
    /// Distance to the nearest living teammate, or None for the last one alive.
    pub nearest_teammate: Option<f32>,
    /// How much the team's chance to win the round went down, 0 to 1. This is an
    /// estimate, see `winprob`.
    pub cost: f32,
    pub command: String,
    pub timeline: Vec<Moment>,
    pub flags: Vec<Flag>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Review {
    pub map: String,
    pub player: PlayerId,
    pub rounds: usize,
    pub deaths: Vec<Death>,
    /// Buy flags of rounds without a death that the rules judge: the player survived,
    /// or died outside of play.
    pub other_flags: Vec<Flag>,
}

pub fn goto(m: &Match, tick: i32) -> String {
    format!("demo_gototick {}", (tick - m.ticks_in(LEAD_IN)).max(0))
}

impl Review {
    /// Deaths that the rules judge.
    pub fn judged(&self) -> usize {
        self.deaths.iter().filter(|d| d.in_play).count()
    }
}

/// Everything the rules need to know about a death.
pub struct DeathContext<'a> {
    pub m: &'a Match,
    pub kill: &'a Kill,
    /// Index in `Match::kills`.
    pub index: usize,
    pub round: &'a Round,
    pub player: PlayerId,
    pub side: Side,
    /// The player in the last tick before the death.
    pub me: &'a PlayerTick,
    /// The killer in the same tick, if it was an enemy who is still alive.
    pub killer: Option<(PlayerId, &'a PlayerTick)>,
}

impl<'a> DeathContext<'a> {
    pub fn new(m: &'a Match, index: usize) -> Option<Self> {
        let kill = &m.kills[index];
        let round = &m.rounds[kill.round];
        let player = kill.victim;
        let killer = kill.attacker.filter(|_| !kill.friendly);
        Some(DeathContext {
            m,
            kill,
            index,
            round,
            player,
            side: round.side(player)?,
            me: m.before(player, kill.tick)?,
            killer: killer.and_then(|k| Some((k, m.before(k, kill.tick)?))),
        })
    }

    /// Living teammates with their distance, nearest first.
    pub fn teammates(&self) -> Vec<(PlayerId, f32)> {
        let mut out: Vec<(PlayerId, f32)> = self
            .round
            .team(self.side)
            .filter(|&p| p != self.player)
            .filter_map(|p| Some((p, distance(self.m.at(p, self.me.tick)?.pos, self.me.pos))))
            .collect();
        out.sort_by(|a, b| a.1.total_cmp(&b.1));
        out
    }

    /// Seconds between the end of the freeze time and the death.
    pub fn time(&self) -> f32 {
        self.m.seconds(self.kill.tick - self.round.freeze_end_tick)
    }
}

/// Reviews all deaths of a player in one match.
pub fn review(m: &Match, player: PlayerId) -> Review {
    let mut deaths = Vec::new();
    let mut buy_flags: Vec<Flag> =
        (0..m.rounds.len()).filter_map(|r| rules::poor_buy(m, r, player)).collect();

    for index in 0..m.kills.len() {
        if m.kills[index].victim != player {
            continue;
        }
        let Some(ctx) = DeathContext::new(m, index) else { continue };
        let (kill, round) = (ctx.kill, ctx.round);
        let (t, ct) = winprob::alive_at(m, kill.round, kill.tick);
        let (own, enemies) = if ctx.side == Side::T { (t, ct) } else { (ct, t) };
        let planted = round.plant.is_some_and(|p| p.tick <= kill.tick);
        let traded = trade_of(m, index).is_some();
        let in_play = round.in_play(kill.tick);

        let mut flags = if in_play { rules::check_death(&ctx) } else { Vec::new() };
        let buy = buy_flags.iter().position(|f| f.round == round.number && in_play);
        flags.extend(buy.map(|i| buy_flags.remove(i)));
        deaths.push(Death {
            round: round.number,
            tick: kill.tick,
            side: ctx.side,
            time: ctx.time(),
            place: m.place(ctx.me).to_string(),
            killer: ctx.killer.map(|(k, _)| k),
            killer_weapon: kill.weapon.clone(),
            team_alive: own,
            enemies_alive: enemies,
            bomb_planted: planted,
            traded,
            round_won: round.winner == Some(ctx.side),
            in_play,
            nearest_teammate: ctx.teammates().first().map(|t| t.1),
            cost: if !in_play {
                0.0
            } else {
                winprob::cost(own, enemies, ctx.side, planted, traded).max(0.0)
            },
            command: goto(m, kill.tick),
            timeline: timeline::before_death(&ctx),
            flags,
        });
    }
    Review {
        map: m.map.clone(),
        player,
        rounds: (0..m.rounds.len()).filter(|&r| crate::stats::played(m, r, player)).count(),
        deaths,
        other_flags: buy_flags,
    }
}
