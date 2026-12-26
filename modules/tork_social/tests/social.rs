use tork_social::{
    CrimeKind, CrimeLedger, PosterState, Profession, Rank, RelationshipGraph, Reputation,
    ReputationTier, WantedPoster,
};

#[test]
fn reputation_tiers_and_clamping() {
    let mut rep = Reputation::new(1.0);
    assert_eq!(rep.tier("shaolin"), ReputationTier::Neutral);
    rep.adjust("shaolin", 50.0);
    assert_eq!(rep.tier("shaolin"), ReputationTier::Honoured);
    rep.adjust("shaolin", 100.0); // clamps at 100
    assert_eq!(rep.score("shaolin"), 100.0);
    assert_eq!(rep.tier("shaolin"), ReputationTier::Revered);
    rep.adjust("beggars", -80.0);
    assert_eq!(rep.tier("beggars"), ReputationTier::Hated);
    assert!(rep.is_hostile("beggars"));
    assert!(!rep.is_hostile("shaolin"));
    assert_eq!(rep.score("unknown-faction"), 0.0);
}

#[test]
fn reputation_decays_toward_neutral_without_overshoot() {
    let mut rep = Reputation::new(2.0); // 2 points/day
    rep.adjust("wudang", 30.0);
    rep.adjust("bandits", -9.0);
    rep.tick_days(10.0);
    assert_eq!(rep.score("wudang"), 10.0);
    assert_eq!(rep.score("bandits"), 0.0, "decay stops at neutral");
    let ranked = rep.ranked();
    assert_eq!(ranked[0].0, "wudang");
}

#[test]
fn unseen_crime_has_no_bounty() {
    let mut ledger = CrimeLedger::new();
    ledger.commit(CrimeKind::Murder, "luoyang", &[]);
    assert_eq!(ledger.total_bounty(), 0);
    // With no witnesses it is forgotten on the first tick.
    assert_eq!(ledger.tick_days(1.0), 1);
    assert!(ledger.crimes().is_empty());
}

#[test]
fn witnessed_crime_bounty_scales_and_decays_with_memory() {
    let mut ledger = CrimeLedger::new();
    ledger.commit(CrimeKind::Theft, "luoyang", &[11]);
    assert_eq!(ledger.bounty_in("luoyang"), 100);
    assert_eq!(ledger.bounty_in("kaifeng"), 0, "jurisdiction matters");
    // Theft memory window is 5 days: halfway, bounty halves.
    ledger.tick_days(2.5);
    assert_eq!(ledger.bounty_in("luoyang"), 50);
    // After the window, forgotten entirely.
    assert_eq!(ledger.tick_days(2.5), 1);
    assert_eq!(ledger.total_bounty(), 0);
}

#[test]
fn extra_witnesses_raise_bounty_and_silencing_works() {
    let mut ledger = CrimeLedger::new();
    ledger.commit(CrimeKind::Assault, "luoyang", &[1, 2, 3]);
    // 250 base, +20% for two extra witnesses.
    assert_eq!(ledger.bounty_in("luoyang"), 300);
    ledger.silence_witness(1);
    ledger.silence_witness(2);
    assert_eq!(ledger.bounty_in("luoyang"), 250, "one witness left");
    ledger.silence_witness(3);
    assert_eq!(ledger.bounty_in("luoyang"), 0, "no witnesses, no bounty");
}

#[test]
fn wanted_poster_lifecycle() {
    let mut poster = WantedPoster::new("luoyang", 100);
    assert!(!poster.is_wanted());
    // Below threshold: no poster.
    assert!(!poster.update(50, 1.0));
    assert_eq!(poster.state, PosterState::None);
    // Crosses threshold: issued.
    assert!(poster.update(250, 0.0));
    assert!(poster.is_wanted());
    assert_eq!(poster.amount, 250);
    assert_eq!(poster.wanted_level(), 2);
    // Bounty grows: poster amount follows the peak...
    poster.update(900, 1.0);
    assert_eq!(poster.amount, 900);
    assert_eq!(poster.wanted_level(), 4);
    // ...and does not flicker down as memories decay.
    poster.update(300, 1.0);
    assert_eq!(poster.amount, 900);
    // Paid off: cleared. Re-issuable later.
    poster.clear();
    assert_eq!(poster.state, PosterState::Cleared);
    assert_eq!(poster.wanted_level(), 0);
    assert!(poster.update(150, 0.0));
    assert!(poster.is_wanted());
    // Bounty decays to nothing: poster expires.
    assert!(poster.update(0, 5.0));
    assert_eq!(poster.state, PosterState::Expired);
}

#[test]
fn profession_ranks_promote_and_report_progress() {
    let mut smith = Profession::new("blacksmith");
    assert_eq!(smith.rank(), Rank::Novice);
    assert_eq!(smith.award(50), None, "no promotion yet");
    assert_eq!(smith.points_to_next(), Some(50));
    assert!((smith.progress() - 0.5).abs() < 1e-6);
    assert_eq!(smith.award(60), Some(Rank::Apprentice));
    assert!(smith.meets(Rank::Apprentice));
    assert!(!smith.meets(Rank::Master));
    // A huge award can skip ranks and reports the landing rank.
    assert_eq!(smith.award(10_000), Some(Rank::Grandmaster));
    assert_eq!(smith.points_to_next(), None);
    assert_eq!(smith.progress(), 1.0);
    assert_eq!(smith.rank().name(), "Grandmaster");
}

#[test]
fn relationship_graph_friends_rivals_and_mutual() {
    let mut graph = RelationshipGraph::new();
    graph.set_mutual(1, 2, 80.0);
    graph.set_affinity(1, 3, 50.0);
    graph.set_affinity(2, 3, 60.0);
    graph.set_affinity(1, 4, -70.0);
    graph.set_affinity(4, 1, 20.0); // directed: 4 likes 1, not mutual

    let friends = graph.friends_of(1);
    assert_eq!(friends.len(), 2);
    assert_eq!(friends[0].0, 2, "strongest first");
    assert_eq!(graph.rivals_of(1), vec![(4, -70.0)]);
    assert_eq!(graph.mutual_friends(1, 2), vec![3]);
    assert_eq!(graph.strongest_bond(1), Some((2, 80.0)));
    assert_eq!(graph.affinity(4, 1), 20.0);
    assert_eq!(graph.affinity(1, 4), -70.0);
}

#[test]
fn introduction_path_follows_friendly_edges() {
    let mut graph = RelationshipGraph::new();
    // 1 - 2 - 3 - 5 chain; 4 is a rival of 2, not a bridge.
    graph.set_mutual(1, 2, 60.0);
    graph.set_mutual(2, 3, 60.0);
    graph.set_mutual(3, 5, 60.0);
    graph.set_affinity(2, 4, -50.0);
    graph.set_mutual(4, 5, 60.0);
    assert_eq!(graph.introduction_path(1, 5), Some(vec![1, 2, 3, 5]));
    assert_eq!(graph.introduction_path(1, 2), Some(vec![1, 2]));
    assert_eq!(graph.introduction_path(1, 1), Some(vec![1]));
    assert_eq!(graph.introduction_path(1, 99), None);
}

#[test]
fn ledger_clear_faction_pays_off_bounty() {
    let mut ledger = CrimeLedger::new();
    ledger.commit(CrimeKind::Theft, "luoyang", &[1]);
    ledger.commit(CrimeKind::Assault, "kaifeng", &[2]);
    let cleared = ledger.clear_faction("luoyang");
    assert_eq!(cleared, 100);
    assert_eq!(ledger.bounty_in("luoyang"), 0);
    assert_eq!(ledger.bounty_in("kaifeng"), 250, "other jurisdiction untouched");
}
