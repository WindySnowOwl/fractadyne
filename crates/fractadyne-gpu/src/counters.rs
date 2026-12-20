//! The GPU event counters and what the live path reads back from them: the slot indices, the histograms (normalization, statistics, traps, gradients), the step statistics, the provenance and the content readings, and their sinks.

use super::*;
