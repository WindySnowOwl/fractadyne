//! The GPU timing around the live passes: the iterate pass's timestamp ring, the pass clock and its readings, the witness stamp, and the counter readback (`CounterRead` and its `pump`).

use super::*;
