// TorkEngine procedural ambience: wind through leaves.
// Own Faust DSP source (MIT). Library functions used:
// no.multinoise, fi.lowpass, fi.highpass (STK-4.3),
// os.osc (STK-4.3). Generated code licence follows the
// input files; see docs/chunk-d.md for the licence audit.
import("stdfaust.lib");

declare name "tork_leaves";
declare author "AeonCoreX";
declare license "MIT";

wind  = hslider("wind", 0.5, 0.0, 1.0, 0.01);
level = hslider("level", 0.8, 0.0, 1.0, 0.01);

// One-pole parameter smoothing (own code, no library).
smooth = *(0.0005) : (+ ~ *(0.9995));

// Slow gust envelope: two incommensurate LFOs so the wind
// never audibly loops. Range roughly [0, 1].
gust = 0.5 + 0.32*os.osc(0.07) + 0.18*os.osc(0.013 + 0.05*wind);
gustAmt = max(0.0, min(1.0, gust)) : smooth;

cutoff = 700.0 + 5200.0 * wind * gustAmt;
amp = level * (0.04 + 0.30 * wind * gustAmt);

leafChannel = fi.highpass(1, 350.0) : fi.lowpass(2, cutoff) : *(amp);

process = no.multinoise(2) : par(i, 2, leafChannel);
