//! Every integration test of this crate in one program: one build and
//! link instead of one per file (owner, 2026-11-27: the test builds took
//! too long). Each file is a module, as it was a program.

mod approx;
mod curved;
mod fillet_session;
mod fit_helper;
mod fits;
mod joints;
mod new_loop;
mod owner_cylinder;
mod owner_session_11;
mod owner_session_12;
mod owner_session_13;
mod owner_session_6;
mod owner_session_7;
mod probe30;
mod replay_time;
mod session;
mod slow_cases;
mod soften;
mod solids;
mod styles;
mod timing;
mod turned;
