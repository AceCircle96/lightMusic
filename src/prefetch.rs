//! Next-song prefetch bookkeeping (pure logic, unit-tested).
//!
//! While a song plays, the next queue song is downloaded in full
//! into the cache in the background at low priority (direct
//! InnerTube resolve + ureq download, no yt-dlp process), so the
//! song change itself is a plain cache hit: no resolve, no
//! download, no CPU spike stuttering a game on a 2-core laptop.
//! A prefetched song is keyed by the cache stem (videoId + quality);
//! any queue/manual/quality change makes it mismatch and it is
//! dropped (in RAM mode its bytes are removed again).

/// Should a prefetch download be started for the next song?
/// Skips when there is no next song, when it is already cached
/// (cache hit needs no download), or when this exact stem is
/// already prefetched / already being downloaded.
pub fn should_prefetch(
    next_stem: Option<&str>,
    next_cached: bool,
    prefetched_stem: Option<&str>,
    in_flight_stem: Option<&str>,
) -> bool {
    let Some(stem) = next_stem else { return false };
    if next_cached {
        return false;
    }
    if prefetched_stem == Some(stem) {
        return false;
    }
    if in_flight_stem == Some(stem) {
        return false;
    }
    true
}

/// Is the prefetched song the one about to play? A mismatch (queue
/// changed, manual pick, quality changed) means the prefetched
/// entry is stale and must be dropped, never carried across queues.
pub fn matches(prefetched_stem: Option<&str>, stem: &str) -> bool {
    prefetched_stem == Some(stem)
}

/// Accept a finished prefetch download only if it still targets
/// the song that is next in the queue right now.
pub fn accept(finished_stem: &str, current_next_stem: Option<&str>) -> bool {
    current_next_stem == Some(finished_stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefetch_only_for_uncached_next_song() {
        assert!(should_prefetch(Some("a-high"), false, None, None));
        // No next song.
        assert!(!should_prefetch(None, false, None, None));
        // Already cached: no download needed.
        assert!(!should_prefetch(Some("a-high"), true, None, None));
        // Already prefetched / in flight: no spam.
        assert!(!should_prefetch(Some("a-high"), false, Some("a-high"), None));
        assert!(!should_prefetch(Some("a-high"), false, None, Some("a-high")));
        // Different stem (quality changed) prefetches again.
        assert!(should_prefetch(Some("a-low"), false, Some("a-high"), None));
    }

    #[test]
    fn matches_exact_stem_only() {
        assert!(matches(Some("a-high"), "a-high"));
        // Manual pick / queue change: stale, dropped.
        assert!(!matches(Some("a-high"), "b-high"));
        // Quality change changes the stem, so it cannot match.
        assert!(!matches(Some("a-high"), "a-low"));
        assert!(!matches(None, "a-high"));
    }

    #[test]
    fn accept_only_if_still_next() {
        assert!(accept("a-high", Some("a-high")));
        // Queue moved on while downloading: result discarded.
        assert!(!accept("a-high", Some("b-high")));
        assert!(!accept("a-high", None));
    }
}
