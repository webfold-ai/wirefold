//! Standalone extraction and property tests of the production extent check.
#[path = "../../../src/transfer/extent.rs"]
pub mod extent;

#[cfg(test)]
mod tests {
    use super::extent::checked_extent;
    use hegel::{generators as gs, TestCase};

    #[hegel::test]
    fn exact_machine_extent(tc: TestCase) {
        let a = tc.draw(gs::integers::<usize>());
        let b = tc.draw(gs::integers::<usize>());
        let limit = tc.draw(gs::integers::<usize>());
        for end in [limit, usize::MAX, a, a.saturating_add(b)] {
            let expected = a.checked_add(b).filter(|&e| e > a && e <= end);
            assert_eq!(checked_extent(a, b, end), expected);
        }
    }

    #[hegel::test]
    fn two_steps_preserve_coverage(tc: TestCase) {
        let a = tc.draw(gs::integers::<usize>());
        let b = tc.draw(gs::integers::<usize>());
        let limit = tc.draw(gs::integers::<usize>());
        let acc = checked_extent(0, a, limit).and_then(|n| checked_extent(n, b, limit));
        assert_eq!(
            acc,
            a.checked_add(b).filter(|&n| a > 0 && b > 0 && n <= limit)
        );
    }
}
