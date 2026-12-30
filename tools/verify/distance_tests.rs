#[cfg(test)]
mod distance_checks {
    use super::Vec2;

    #[test]
    fn distance_includes_both_axes() {
        let a = Vec2::new(-2.0, 7.0);
        let b = Vec2::new(1.0, 3.0);
        assert_eq!(Vec2::distance(a, b), 5.0);
        assert_eq!(Vec2::distance(b, a), 5.0);
        assert_eq!(Vec2::distance(a, a), 0.0);
    }
}
