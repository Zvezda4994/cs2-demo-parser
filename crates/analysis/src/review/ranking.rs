//! Puts the flags of many matches together: which mistakes keep coming back and
//! how much they cost.

use super::{Confidence, Flag, Review, Rule};
use serde::Serialize;

/// Fewer than this is not a habit.
const RECURRING: usize = 3;

#[derive(Debug, Clone, Serialize)]
pub struct Mistake {
    pub rule: Rule,
    pub title: &'static str,
    pub limits: &'static str,
    pub count: usize,
    /// In how many of the matches it happened.
    pub matches: usize,
    pub recurring: bool,
    /// Sum of the win chance lost in the deaths with this flag, in rounds. A
    /// death can have more than one flag, so these can't be added up.
    pub cost: f32,
    /// The same, with each flag weighted by its confidence. The list is sorted
    /// by this.
    pub score: f32,
    /// How many of the deaths (for buys: rounds) have this flag, 0 to 1.
    pub rate: f32,
    /// The same number for everyone else in these matches.
    pub others_rate: f32,
    /// The most expensive examples: match number, round, command, cost.
    pub examples: Vec<Example>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Example {
    /// Index of the match in the input.
    pub demo: usize,
    pub round: i32,
    pub cost: f32,
    pub confidence: Confidence,
    pub command: String,
}

/// All flags with the cost of the death they belong to.
fn flags(review: &Review) -> impl Iterator<Item = (&Flag, f32)> {
    let in_deaths = review.deaths.iter().flat_map(|d| d.flags.iter().map(move |f| (f, d.cost)));
    in_deaths.chain(review.other_flags.iter().map(|f| (f, 0.0)))
}

fn rate(reviews: &[Review], rule: Rule) -> f32 {
    let count: usize =
        reviews.iter().map(|r| flags(r).filter(|(f, _)| f.rule == rule).count()).sum();
    let chances: usize = reviews
        .iter()
        .map(|r| match rule {
            Rule::PoorBuy => r.rounds,
            _ => r.deaths.iter().filter(|d| !d.after_round).count(),
        })
        .sum();
    count as f32 / chances.max(1) as f32
}

/// `mine` has one review per match, `others` has the reviews of everyone else in
/// those matches.
pub fn rank(mine: &[Review], others: &[Review]) -> Vec<Mistake> {
    let mut out: Vec<Mistake> = Rule::ALL
        .into_iter()
        .filter_map(|rule| {
            let mut examples: Vec<Example> = mine
                .iter()
                .enumerate()
                .flat_map(|(demo, r)| {
                    flags(r).filter(|(f, _)| f.rule == rule).map(move |(f, cost)| Example {
                        demo,
                        round: f.round,
                        cost,
                        confidence: f.confidence,
                        command: f.command.clone(),
                    })
                })
                .collect();
            if examples.is_empty() {
                return None;
            }
            let mut matches: Vec<usize> = examples.iter().map(|e| e.demo).collect();
            matches.dedup();
            examples.sort_by(|a, b| b.cost.total_cmp(&a.cost));
            Some(Mistake {
                rule,
                title: rule.title(),
                limits: rule.limits(),
                count: examples.len(),
                matches: matches.len(),
                recurring: examples.len() >= RECURRING,
                cost: examples.iter().map(|e| e.cost).sum(),
                score: examples.iter().map(|e| e.cost * e.confidence.weight()).sum(),
                rate: rate(mine, rule),
                others_rate: rate(others, rule),
                examples: examples.into_iter().take(3).collect(),
            })
        })
        .collect();
    // Habits first, then by cost.
    out.sort_by(|a, b| b.recurring.cmp(&a.recurring).then(b.score.total_cmp(&a.score)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Side;
    use crate::review::review;
    use crate::testing::Builder;

    #[test]
    fn ranking_counts_over_matches() {
        // Player 0 dies far from the only teammate in every round.
        let mut b = Builder::new(&[Side::T, Side::T, Side::Ct, Side::Ct]);
        for _ in 0..2 {
            b.round(Side::Ct);
            b.kill(30.0, 2, 0);
        }
        let m = b.build_with(|p, t| t.pos[0] = p as f32 * 1500.0);
        let mine = [review(&m, 0), review(&m, 0)];
        let others: Vec<Review> = (1..4).map(|p| review(&m, p)).collect();
        let ranking = rank(&mine, &others);

        assert_eq!(ranking[0].rule, Rule::UntradedDeath);
        assert_eq!((ranking[0].count, ranking[0].matches, ranking[0].recurring), (4, 2, true));
        assert_eq!((ranking[0].rate, ranking[0].others_rate), (1.0, 0.0));
        // Same deaths, same cost, but less confidence.
        assert_eq!(ranking[1].rule, Rule::FarFromTeammates);
        assert_eq!(ranking[0].cost, ranking[1].cost);
        assert!(ranking[0].score > ranking[1].score);
    }

    #[test]
    fn no_reviews_no_mistakes() {
        assert!(rank(&[], &[]).is_empty());
    }
}
