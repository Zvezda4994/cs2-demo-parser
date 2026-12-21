//! The made-up match, from the file to the stats and the review. What happens in
//! it is written above `match_file` in the test-demo crate.
#![allow(clippy::unwrap_used, clippy::panic)]

use demo_analysis::collect::load;
use demo_analysis::model::*;
use demo_analysis::review::{review, Rule};
use demo_analysis::stats;

fn made_up_match() -> Match {
    let (m, error) = load(&test_demo::match_file()).unwrap();
    assert!(error.is_none(), "{error:?}");
    m
}

#[test]
fn rounds_and_economy() {
    let m = made_up_match();
    assert_eq!(m.map, "de_test");
    let names: Vec<&str> = m.players.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Alpha", "Bravo", "Charlie", "Delta"]);

    let ticks: Vec<_> = m
        .rounds
        .iter()
        .map(|r| (r.number, r.start_tick, r.freeze_end_tick, r.end_tick, r.last_tick))
        .collect();
    assert_eq!(ticks, [(1, 64, 128, 500, 699), (2, 700, 764, 2264, 2399)]);
    assert_eq!((m.rounds[0].winner, m.rounds[1].winner), (Some(Side::T), Some(Side::Ct)));
    assert!(m.rounds.iter().all(|r| r.reason == EndReason::Elimination));

    for p in m.rounds.iter().flat_map(|r| r.players.iter().flatten()) {
        assert_eq!((p.start_money, p.spent, p.money_left), (4000, 3700, 300));
        assert_eq!((p.equipment_value, p.armor, p.helmet), (3700, true, true));
        assert_eq!(p.weapon.name(), if p.side == Side::T { "ak47" } else { "m4a1" });
    }
}

#[test]
fn tick_records() {
    let m = made_up_match();
    let walking = m.at(0, 300).unwrap();
    assert_eq!((walking.pos, walking.vel), ([344.0, 0.0, 0.0], [128.0, 0.0, 0.0]));
    assert_eq!((walking.yaw, walking.health, walking.money, walking.ammo), (90.0, 100, 300, 30));
    // Moved to the spawn at the start of round 2. That is not a speed.
    assert_eq!(m.at(1, 700).unwrap().vel, [0.0; 3]);
    // Blind for 2 seconds from tick 260.
    assert_eq!(m.at(3, 260 + 64).unwrap().blind_left, 1.0);
    // Nobody has records in the warmup or while dead.
    assert!(m.at(0, 63).is_none() && m.at(2, 320).is_none() && m.at(2, 319).is_some());

    let [flash] = &m.grenades[..] else { panic!("{:?}", m.grenades) };
    assert_eq!((flash.player, flash.throw_tick, flash.effect_tick), (0, 200, Some(260)));
    assert_eq!(flash.effect_pos, Some([700.0, 300.0, 10.0]));
}

#[test]
fn numbers_of_the_players() {
    let all = stats::compute(&made_up_match(), |_, _| true);
    let get = |i: usize| &all[i];
    let kd: Vec<_> = (0..4).map(|i| (get(i).kills, get(i).deaths)).collect();
    assert_eq!(kd, [(1, 2), (1, 1), (1, 1), (2, 1)]);
    // The raw damage of every hit is 140, but nobody had more than 100 health.
    assert_eq!((get(0).damage, get(3).damage), (100, 200));
    assert_eq!((get(0).headshots, get(0).opening_kills, get(2).opening_deaths), (1, 1, 1));
    // Bravo avenged Alpha within 5 seconds.
    assert_eq!((get(1).trade_kills, get(0).traded_deaths), (1, 1));
}

#[test]
fn review_of_the_match() {
    let m = made_up_match();
    let rules = |player| -> Vec<(i32, Rule)> {
        review(&m, player)
            .deaths
            .iter()
            .flat_map(|d| d.flags.iter().map(|f| (f.round, f.rule)))
            .collect()
    };
    // Alpha's first death was traded. In the second one nobody was left.
    assert_eq!(rules(0), [(2, Rule::ShotWhileMoving)]);
    assert_eq!(
        rules(1),
        [(2, Rule::UntradedDeath), (2, Rule::FarFromTeammates), (2, Rule::UnusedUtility)]
    );
}

#[test]
fn a_cut_off_file_gives_the_match_until_there() {
    let data = test_demo::match_file();
    let (m, error) = load(&data[..data.len() / 2]).unwrap();
    assert!(error.is_some());
    assert!(!m.rounds.is_empty() && m.kills.len() < 5);
}
