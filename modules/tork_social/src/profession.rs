//! Profession ranks: points earned in a trade (blacksmith,
//! physician, escort guard, scholar...) climb a named ladder.
//! Ranks gate recipes, dialogue and guild standing; progress to
//! the next rank is queryable for UI.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    Novice = 0,
    Apprentice = 1,
    Journeyman = 2,
    Adept = 3,
    Expert = 4,
    Master = 5,
    Grandmaster = 6,
}

impl Rank {
    pub fn name(&self) -> &'static str {
        match self {
            Rank::Novice => "Novice",
            Rank::Apprentice => "Apprentice",
            Rank::Journeyman => "Journeyman",
            Rank::Adept => "Adept",
            Rank::Expert => "Expert",
            Rank::Master => "Master",
            Rank::Grandmaster => "Grandmaster",
        }
    }

    /// Points required to reach this rank.
    pub fn threshold(&self) -> u32 {
        match self {
            Rank::Novice => 0,
            Rank::Apprentice => 100,
            Rank::Journeyman => 300,
            Rank::Adept => 700,
            Rank::Expert => 1500,
            Rank::Master => 3000,
            Rank::Grandmaster => 6000,
        }
    }

    pub fn next(&self) -> Option<Rank> {
        match self {
            Rank::Novice => Some(Rank::Apprentice),
            Rank::Apprentice => Some(Rank::Journeyman),
            Rank::Journeyman => Some(Rank::Adept),
            Rank::Adept => Some(Rank::Expert),
            Rank::Expert => Some(Rank::Master),
            Rank::Master => Some(Rank::Grandmaster),
            Rank::Grandmaster => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Profession {
    pub name: String,
    pub points: u32,
}

impl Profession {
    pub fn new(name: &str) -> Self {
        Profession { name: name.to_string(), points: 0 }
    }

    pub fn rank(&self) -> Rank {
        let mut rank = Rank::Novice;
        while let Some(next) = rank.next() {
            if self.points >= next.threshold() {
                rank = next;
            } else {
                break;
            }
        }
        rank
    }

    /// Award points; returns the new rank if this award promoted
    /// the profession (for a rank-up event), else None.
    pub fn award(&mut self, points: u32) -> Option<Rank> {
        let before = self.rank();
        self.points = self.points.saturating_add(points);
        let after = self.rank();
        if after != before {
            Some(after)
        } else {
            None
        }
    }

    /// Points still needed for the next rank (None at Grandmaster).
    pub fn points_to_next(&self) -> Option<u32> {
        self.rank()
            .next()
            .map(|next| next.threshold().saturating_sub(self.points))
    }

    /// Progress through the current rank, 0..=1 (1 at Grandmaster).
    pub fn progress(&self) -> f32 {
        let rank = self.rank();
        match rank.next() {
            None => 1.0,
            Some(next) => {
                let span = next.threshold() - rank.threshold();
                if span == 0 {
                    1.0
                } else {
                    ((self.points - rank.threshold()) as f32 / span as f32).clamp(0.0, 1.0)
                }
            }
        }
    }

    pub fn meets(&self, required: Rank) -> bool {
        self.rank() >= required
    }
}
