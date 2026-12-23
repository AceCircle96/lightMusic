//! Click-position mapping for the plain Win32 trackbars.
//!
//! A trackbar's thumb *center* travels between
//! `channel_left + thumb_width/2` and `channel_right - thumb_width/2`,
//! so a click must be mapped over that travel range — not the raw
//! control width, and not the trackbar's built-in page-step, which
//! jumps a fixed amount toward the click instead of landing on it.

/// Value (0..=max) for a click at client x, given the trackbar's
/// channel rect (TBM_GETCHANNELRECT) and thumb width
/// (TBM_GETTHUMBRECT). Clicks outside the travel range clamp to the
/// ends: far left = 0, far right = max, middle = max/2.
pub fn value_from_x(x: i32, channel_left: i32, channel_right: i32, thumb_width: i32, max: i32) -> i32 {
    if max <= 0 {
        return 0;
    }
    let thumb = thumb_width.max(0) as f64;
    let start = channel_left as f64 + thumb / 2.0;
    let travel = (channel_right - channel_left) as f64 - thumb;
    if travel <= 0.0 {
        return 0;
    }
    let frac = ((x as f64 - start) / travel).clamp(0.0, 1.0);
    (frac * max as f64).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    // Channel 10..410 (400 wide), thumb 20 wide: thumb center travels
    // 20..400, so x=20 -> 0, x=210 -> half, x=400 -> max.
    #[test]
    fn click_maps_proportionally_with_thumb_width() {
        assert_eq!(value_from_x(20, 10, 410, 20, 1000), 0);
        assert_eq!(value_from_x(210, 10, 410, 20, 1000), 500);
        assert_eq!(value_from_x(400, 10, 410, 20, 1000), 1000);
        // Quarter / three-quarter points of the travel range.
        assert_eq!(value_from_x(115, 10, 410, 20, 1000), 250);
        assert_eq!(value_from_x(305, 10, 410, 20, 1000), 750);
    }

    #[test]
    fn clicks_outside_travel_range_clamp() {
        assert_eq!(value_from_x(-50, 10, 410, 20, 1000), 0);
        assert_eq!(value_from_x(10, 10, 410, 20, 1000), 0);
        assert_eq!(value_from_x(410, 10, 410, 20, 1000), 1000);
        assert_eq!(value_from_x(9999, 10, 410, 20, 1000), 1000);
        // Volume scale behaves the same.
        assert_eq!(value_from_x(210, 10, 410, 20, 100), 50);
        assert_eq!(value_from_x(0, 10, 410, 20, 100), 0);
    }
}
