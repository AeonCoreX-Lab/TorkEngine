//! Wanted-poster state per faction: when the enforceable bounty
//! crosses a threshold the faction posts a wanted notice (guards
//! act on sight, bounty hunters may spawn); paying/surrendering
//! clears it; if the bounty decays away the poster is taken
//! down as expired. The poster tracks the peak bounty so the
//! printed amount does not flicker as memories decay.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PosterState {
    None,
    Active,
    Cleared,
    Expired,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WantedPoster {
    pub faction: String,
    pub state: PosterState,
    /// Amount printed on the poster (peak bounty while active).
    pub amount: u32,
    /// Bounty at or above which a poster is issued.
    pub issue_threshold: u32,
    pub days_active: f32,
}

impl WantedPoster {
    pub fn new(faction: &str, issue_threshold: u32) -> Self {
        WantedPoster {
            faction: faction.to_string(),
            state: PosterState::None,
            amount: 0,
            issue_threshold,
            days_active: 0.0,
        }
    }

    pub fn is_wanted(&self) -> bool {
        self.state == PosterState::Active
    }

    /// Re-evaluate against the current enforceable bounty.
    /// Returns true when the state changed (for UI/news events).
    pub fn update(&mut self, current_bounty: u32, days_passed: f32) -> bool {
        let before = self.state;
        match self.state {
            PosterState::Active => {
                self.days_active += days_passed.max(0.0);
                self.amount = self.amount.max(current_bounty);
                if current_bounty == 0 {
                    self.state = PosterState::Expired;
                    self.amount = 0;
                    self.days_active = 0.0;
                }
            }
            _ => {
                if current_bounty >= self.issue_threshold {
                    self.state = PosterState::Active;
                    self.amount = current_bounty;
                    self.days_active = 0.0;
                }
            }
        }
        self.state != before
    }

    /// Bounty paid or surrender accepted: poster comes down.
    /// Caller clears the underlying crimes in the ledger.
    pub fn clear(&mut self) {
        if self.state == PosterState::Active {
            self.state = PosterState::Cleared;
            self.amount = 0;
            self.days_active = 0.0;
        }
    }

    /// Wanted level 0..=5 from the printed amount, for guard
    /// response scaling.
    pub fn wanted_level(&self) -> u32 {
        if !self.is_wanted() {
            return 0;
        }
        match self.amount {
            0..=99 => 1,
            100..=299 => 2,
            300..=699 => 3,
            700..=1499 => 4,
            _ => 5,
        }
    }
}
