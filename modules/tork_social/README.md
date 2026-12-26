# tork_social — social memory layer (Rust)

Own implementation of persistent social state for a wuxia
world, zero external dependencies.

**Position in the engine:** pure data/logic layer. No rendering,
no networking, no save format imposed — the caller serialises
these structs with the engine's persistence layer and feeds
events in (crime committed, gift given, points earned).

## What it does

- **Faction reputation:** score in [-100, 100] per faction,
  named tiers (Hated..Revered), hostility query, slow decay
  toward neutral, ranked listing for UI.
- **Crime / witness memory:** a crime's bounty exists only
  through witnesses. Each witness's memory decays over a
  per-crime window (trespass 2 days, murder 30); bounty scales
  with the strongest memory plus a capped bonus per extra
  witness; unseen crimes are free, silencing witnesses
  (bribe/intimidate/kill) removes their memory, fully-forgotten
  crimes drop out of the ledger. Bounties are per-jurisdiction.
- **Wanted poster:** issued when a faction's enforceable bounty
  crosses a threshold, prints the peak amount (no flicker as
  memories decay), wanted level 0..=5 for guard response,
  cleared on payment/surrender, expired when the bounty decays
  to zero.
- **Profession ranks:** Novice..Grandmaster ladder over points,
  promotion events on award (rank skips reported), progress and
  points-to-next for UI, rank gating query.
- **Relationship graph:** directed affinity edges [-100, 100];
  friends/rivals (sorted), mutual friends, strongest bond, and
  shortest introduction path through friendly edges.

## Honest limits

State and queries only: no NPC AI decisions, no dialogue, no
guard behaviour, no economy — gameplay consumes these numbers.
Memory decay is linear and uniform per crime kind (no
personality-based remembering); reputation decay is a flat
drift, not event-driven forgiveness. All thresholds, bounties
and windows are tuning seeds. CPU reference logic only —
editor/GDExtension wiring is queued, not present.

## Tests

`cargo test --release` — reputation tiers/clamping/decay,
unseen-crime freedom, witness bounty scaling and memory decay,
extra-witness bonus and silencing, poster lifecycle
(issue/peak/clear/re-issue/expire), profession promotion and
progress, graph friends/rivals/mutual/bond, introduction path,
per-faction bounty clearing.
