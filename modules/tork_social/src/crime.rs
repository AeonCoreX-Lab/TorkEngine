//! Crime and witness memory. A crime only becomes a bounty
//! through witnesses: each witness carries a memory strength
//! that decays over days; when every witness has forgotten (or
//! been dealt with), the crime stops counting. Severity sets the
//! base bounty; witness count scales how much of it is actually
//! enforceable — an unseen crime is free, a market-square murder
//! is not.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrimeKind {
    Trespass,
    Theft,
    Assault,
    Murder,
    Arson,
}

impl CrimeKind {
    /// Base bounty in coin for a fully-witnessed crime.
    pub fn base_bounty(&self) -> u32 {
        match self {
            CrimeKind::Trespass => 25,
            CrimeKind::Theft => 100,
            CrimeKind::Assault => 250,
            CrimeKind::Arson => 600,
            CrimeKind::Murder => 1000,
        }
    }

    /// How long a witness remembers, in days, before decay.
    pub fn memory_days(&self) -> f32 {
        match self {
            CrimeKind::Trespass => 2.0,
            CrimeKind::Theft => 5.0,
            CrimeKind::Assault => 9.0,
            CrimeKind::Arson => 14.0,
            CrimeKind::Murder => 30.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Witness {
    pub npc_id: u64,
    /// 1.0 = fresh memory, decays to 0 = forgotten.
    pub memory: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CrimeRecord {
    pub id: u64,
    pub kind: CrimeKind,
    pub faction: String,
    pub witnesses: Vec<Witness>,
    /// Days since the crime.
    pub age_days: f32,
}

impl CrimeRecord {
    /// Witnesses who still remember anything.
    pub fn remembering_witnesses(&self) -> usize {
        self.witnesses.iter().filter(|w| w.memory > 0.0).count()
    }

    /// Enforceable bounty: base scaled by the strongest witness
    /// memory, with a small bonus per extra witness (capped).
    /// No remembering witness = no bounty.
    pub fn bounty(&self) -> u32 {
        let strongest = self
            .witnesses
            .iter()
            .map(|w| w.memory)
            .fold(0.0f32, f32::max);
        if strongest <= 0.0 {
            return 0;
        }
        let extra = (self.remembering_witnesses().saturating_sub(1) as f32 * 0.1).min(0.5);
        (self.kind.base_bounty() as f32 * strongest * (1.0 + extra)).round() as u32
    }

    pub fn is_forgotten(&self) -> bool {
        self.remembering_witnesses() == 0
    }
}

#[derive(Debug, Clone, Default)]
pub struct CrimeLedger {
    crimes: Vec<CrimeRecord>,
    next_id: u64,
}

impl CrimeLedger {
    pub fn new() -> Self {
        CrimeLedger { crimes: Vec::new(), next_id: 1 }
    }

    /// Record a crime witnessed by `witness_ids` (may be empty —
    /// an unseen crime is recorded but carries no bounty).
    /// Returns the crime id.
    pub fn commit(&mut self, kind: CrimeKind, faction: &str, witness_ids: &[u64]) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.crimes.push(CrimeRecord {
            id,
            kind,
            faction: faction.to_string(),
            witnesses: witness_ids
                .iter()
                .map(|&npc_id| Witness { npc_id, memory: 1.0 })
                .collect(),
            age_days: 0.0,
        });
        id
    }

    /// A witness is silenced (bribed, intimidated, dead): their
    /// memory of every crime is wiped.
    pub fn silence_witness(&mut self, npc_id: u64) {
        for crime in self.crimes.iter_mut() {
            for witness in crime.witnesses.iter_mut() {
                if witness.npc_id == npc_id {
                    witness.memory = 0.0;
                }
            }
        }
    }

    /// Advance time: witness memories decay linearly over the
    /// crime's memory window; fully-forgotten crimes are dropped.
    /// Returns how many crimes were forgotten this tick.
    pub fn tick_days(&mut self, days: f32) -> usize {
        if days <= 0.0 {
            return 0;
        }
        for crime in self.crimes.iter_mut() {
            crime.age_days += days;
            let decay = days / crime.kind.memory_days();
            for witness in crime.witnesses.iter_mut() {
                witness.memory = (witness.memory - decay).max(0.0);
            }
        }
        let before = self.crimes.len();
        self.crimes.retain(|c| !c.is_forgotten());
        before - self.crimes.len()
    }

    pub fn crimes(&self) -> &[CrimeRecord] {
        &self.crimes
    }

    /// Total enforceable bounty within one faction's jurisdiction.
    pub fn bounty_in(&self, faction: &str) -> u32 {
        self.crimes
            .iter()
            .filter(|c| c.faction == faction)
            .map(|c| c.bounty())
            .sum()
    }

    pub fn total_bounty(&self) -> u32 {
        self.crimes.iter().map(|c| c.bounty()).sum()
    }

    /// Clear all crimes in a faction (bounty paid / pardoned).
    /// Returns the bounty that was cleared.
    pub fn clear_faction(&mut self, faction: &str) -> u32 {
        let cleared = self.bounty_in(faction);
        self.crimes.retain(|c| c.faction != faction);
        cleared
    }
}
