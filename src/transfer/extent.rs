//! Shared production guard and Charon extraction root. Subtract only after
//! checking the offset. The accepted sum fits even when limit is usize::MAX.
pub fn checked_extent(offset: usize, length: usize, limit: usize) -> Option<usize> {
    if length == 0 || offset > limit || length > limit - offset {
        None
    } else {
        Some(offset + length)
    }
}
