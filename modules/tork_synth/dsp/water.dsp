// TorkEngine procedural ambience: stream / shoreline water.
// Own Faust DSP source (MIT). Library functions used:
// no.multinoise, fi.lowpass, fi.highpass, fi.resonlp
// (STK-4.3), os.osc (STK-4.3). Generated code licence
// follows the input files; see docs/chunk-d.md.
import("stdfaust.lib");

declare name "tork_water";
declare author "AeonCoreX";
declare license "MIT";

flow  = hslider("flow", 0.5, 0.0, 1.0, 0.01);
level = hslider("level", 0.8, 0.0, 1.0, 0.01);

smooth = *(0.0005) : (+ ~ *(0.9995));

// Slow surge so the stream breathes instead of hissing flat.
surge = 0.5 + 0.5*os.osc(0.11 + 0.2*flow);
surgeAmt = surge : smooth;

// Bubble resonance wandering in the 400-1400 Hz band.
bubbleFreq = 400.0 + 1000.0 * (0.5 + 0.5*os.osc(0.31));

bodyCutoff = 500.0 + 1600.0 * flow;
amp = level * (0.03 + 0.26 * flow) * (0.7 + 0.3*surgeAmt);

waterChannel =
    _ <: fi.lowpass(2, bodyCutoff),
         (fi.resonlp(bubbleFreq, 6.0, 0.6) : fi.highpass(1, 250.0))
    :> *(amp);

process = no.multinoise(2) : par(i, 2, waterChannel);
