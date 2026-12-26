// Source equivalent of gate.json, written for this module's tests.
// gate.json is hand-compiled to the inklecate JSON format (the structure
// inklecate emits for this source); no Ink compiler output is bundled.

VAR coins = 3
VAR met = true

The gate creaks. # location:gate
You have {coins} coins.
-> gate

=== gate ===
* [Pay the toll]
    {coins >= 2: The guard nods.}
    ~ coins = coins - 2
    -> inside
* {met} [Ask about the road]
    The guard points north.
    ~ met = true
    -> gate
* [Walk away] -> road
* -> END

=== inside ===
Inside the walls.
Gate visits: {gate}.
-> END

=== road ===
You walk away.
-> END
