//! Depresiasi harian dengan nilai uang dalam sen dan persentase residu dalam basis poin.
pub fn book_value(cost: i64, salvage_bps: i32, elapsed_days: i32, life_days: i32) -> Option<i64> {
    if cost < 0 || !(0..=10000).contains(&salvage_bps) || life_days <= 0 {
        return None;
    }
    let total = i128::from(life_days) * 10000;
    let consumed = i128::from(elapsed_days.clamp(0, life_days)) * i128::from(10000 - salvage_bps);
    Some(((i128::from(cost) * (total - consumed) + total / 2) / total) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn straight_line_with_residual_floor() {
        for (days, expected) in [
            (-1, 10000),
            (0, 10000),
            (365, 5500),
            (730, 1000),
            (900, 1000),
        ] {
            assert_eq!(book_value(10000, 1000, days, 730), Some(expected));
        }
        assert_eq!(book_value(1, 0, 1, 2), Some(1));
        assert_eq!(book_value(100, 0, 0, 0), None);
    }
}
