use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Placement {
    pub start_u_position: i32,
    pub u_height: i32,
    pub power_draw_watts: i32,
    pub weight_kg: f64,
}
pub fn fits(start: i32, height: i32, rack_height: i32) -> bool {
    (1..=rack_height.min(42)).contains(&start)
        && height > 0
        && height <= rack_height.min(42) - start + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_inclusive_positions_without_overflow() {
        assert!(fits(1, 42, 42));
        assert!(fits(42, 1, 42));
        for (start, height, rack) in [
            (42, 2, 42),
            (1, 0, 42),
            (0, 1, 42),
            (1, i32::MAX, 42),
            (12, 2, 12),
            (43, 1, 48),
        ] {
            assert!(!fits(start, height, rack));
        }
    }
}
