//! A step budget for long work (brief 58, "Not freezing the program"):
//! the heavy steps of a round (a kernel round, a ball solved, a surface
//! fitted) are counted, not timed, so the same input always comes out the
//! same. Work that runs out of steps gives up, as if it could not be done.
//!
//! The count lives with the thread doing the work and is set by the
//! outermost [`within`]: inner work spends from the same budget.

use std::cell::Cell;

thread_local! {
    /// Steps left, and steps spent, while a budget is set.
    static LEFT: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
}

/// Run `f` with `steps` to spend, unless a budget is set already (then
/// `f` spends from that one). Also whether it ran out, and how many steps
/// it spent.
pub(crate) fn within<R>(steps: u64, f: impl FnOnce() -> R) -> (R, bool, u64) {
    if LEFT.with(Cell::get).is_some() {
        return (f(), out(), 0);
    }
    LEFT.with(|c| c.set(Some((steps, 0))));
    let r = f();
    let (left, spent) = LEFT.with(Cell::get).unwrap_or((0, 0));
    LEFT.with(|c| c.set(None));
    (r, left == 0, spent)
}

/// Spend `n` steps: false once the budget is used up (and from then on).
/// Always true when no budget is set.
pub(crate) fn spend(n: u64) -> bool {
    LEFT.with(|c| match c.get() {
        None => true,
        Some((left, spent)) => {
            c.set(Some((left.saturating_sub(n), spent + n)));
            left > n
        }
    })
}

/// Whether a budget is set (work is running inside a [`within`]).
pub(crate) fn set() -> bool {
    LEFT.with(Cell::get).is_some()
}

/// Whether the budget set is used up.
pub(crate) fn out() -> bool {
    LEFT.with(|c| c.get().is_some_and(|(left, _)| left == 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_stops_when_its_steps_run_out_and_inner_work_shares_them() {
        let (n, ran_out, spent) = within(10, || {
            let mut n = 0;
            while spend(3) {
                n += 1;
                // Inner work spends from the same budget.
                let (_, _, inner) = within(1_000, || spend(0));
                assert_eq!(inner, 0);
            }
            n
        });
        assert_eq!((n, ran_out, spent), (3, true, 12));
        assert!(spend(1_000_000), "no budget outside");
        let (_, ran_out, _) = within(10, || spend(5));
        assert!(!ran_out);
    }

    #[test]
    fn a_round_out_of_steps_is_refused_and_changes_nothing() {
        let mut m = crate::primitives::Primitive::Box {
            w: 1.0,
            d: 1.0,
            h: 1.0,
        }
        .build();
        let before = m.clone();
        let e = m.edges().next().unwrap().0;
        let (r, ran_out, _) = within(10, || {
            crate::rounds::round_edges_noted(&mut m, &[e].into(), 0.1, true)
        });
        assert!(ran_out);
        assert_eq!(r.unwrap_err(), crate::rounds::BUSY);
        assert_eq!(m, before);
        // With its own budget it is made.
        assert!(crate::rounds::round_edges_noted(&mut m, &[e].into(), 0.1, true).is_ok());
    }
}
