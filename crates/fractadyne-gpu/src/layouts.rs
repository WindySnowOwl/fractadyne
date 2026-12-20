//! The bind group layouts (iterate, color, gather, accumulation, present, state), the state textures and their bind groups, and the hold and content gates the passes are judged by (`seed_allowed`, `content_after_frame`, `pixels_after_pass`, `serves_hold`, `resumes_without_state`).

use super::*;
