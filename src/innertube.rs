//! InnerTube WEB_REMIX client pieces, mirroring SimpMusic's
//! kotlinYtmusicScraper (Ytmusic.kt / YouTube.kt): same client identity,
//! headers, SAPISIDHASH auth, search filter, browse ids and parsers
//! (generic JSON walk instead of typed renderers).

use crate::model::{ListItem, PlaylistEntry, Session, Song};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

pub const CLIENT_NAME: &str = "WEB_REMIX";
pub const CLIENT_VERSION: &str = "1.20260304.03.00";
pub const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";
pub const ORIGIN: &str = "https://music.youtube.com";
pub const BASE: &str = "https://music.youtube.com/youtubei/v1";
/// Public WEB_REMIX InnerTube key, same one SimpMusic ships.
pub const API_KEY: &str = "AIzaSyC9XL3ZjWddXya6X74dJoCTL-WEYFDNX30";
/// SearchFilter.FILTER_SONG from SimpMusic (URL-encoded as in source).
pub const FILTER_SONG: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D";

pub fn context(visitor_data: Option<&str>) -> Value {
    let mut client = json!({
        "clientName": CLIENT_NAME,
        "clientVersion": CLIENT_VERSION,
        "userAgent": USER_AGENT,
        "gl": "ID",
        "hl": "id"
    });
    // SimpMusic's Context.Client carries visitorData (fetched from
    // sw.js_data / earlier responses); null fields are omitted by its
    // serializer (explicitNulls=false), so omit here too.
    if let Some(vd) = visitor_data {
        if !vd.is_empty() {
            client["visitorData"] = json!(vd);
        }
    }
    json!({ "client": client })
}

pub fn search_body(query: &str, visitor_data: Option<&str>) -> Value {
    json!({ "context": context(visitor_data), "query": query, "params": FILTER_SONG })
}

pub fn browse_body(
    browse_id: &str,
    params: Option<&str>,
    continuation: Option<&str>,
    visitor_data: Option<&str>,
) -> Value {
    let mut b = json!({ "context": context(visitor_data), "browseId": browse_id });
    if let Some(p) = params {
        b["params"] = json!(p);
    }
    if let Some(c) = continuation {
        b["continuation"] = json!(c);
    }
    b
}

pub fn next_body(video_id: &str, visitor_data: Option<&str>) -> Value {
    json!({ "context": context(visitor_data), "videoId": video_id })
}

/// Lyrics tab browseId (MPLY...) from a `next` response: the watch
/// page tabs are Up next / Lyrics / Comments / Related (localized,
/// e.g. "Lirik" in Indonesian), and only the lyrics tab's browseId
/// starts with MPLY.
pub fn find_lyrics_browse_id(root: &Value) -> Option<String> {
    fn walk(v: &Value) -> Option<String> {
        match v {
            Value::Object(map) => {
                if let Some(tab) = map.get("tabRenderer") {
                    if let Some(bid) = tab
                        .pointer("/endpoint/browseEndpoint/browseId")
                        .and_then(|b| b.as_str())
                    {
                        if bid.starts_with("MPLY") {
                            return Some(bid.to_string());
                        }
                    }
                }
                map.values().find_map(walk)
            }
            Value::Array(arr) => arr.iter().find_map(walk),
            _ => None,
        }
    }
    walk(root)
}

/// Plain lyrics text (+ source footer, e.g. "Sumber: Musixmatch")
/// from a lyrics browse response.
pub fn parse_lyrics(root: &Value) -> Option<(String, Option<String>)> {
    fn walk(v: &Value) -> Option<(String, Option<String>)> {
        match v {
            Value::Object(map) => {
                for key in ["musicDescriptionShelfRenderer", "musicLyricsShelfRenderer"] {
                    if let Some(shelf) = map.get(key) {
                        let text = shelf
                            .get("description")
                            .map(|d| runs_text(d))
                            .unwrap_or_default();
                        if !text.trim().is_empty() {
                            let footer = shelf
                                .get("footer")
                                .map(|f| runs_text(f))
                                .filter(|f| !f.trim().is_empty());
                            return Some((text, footer));
                        }
                    }
                }
                map.values().find_map(walk)
            }
            Value::Array(arr) => arr.iter().find_map(walk),
            _ => None,
        }
    }
    walk(root)
}

/// responseContext.visitorData from any InnerTube response, to reuse
/// in later contexts like SimpMusic does.
pub fn extract_visitor_data(v: &Value) -> Option<String> {
    v.pointer("/responseContext/visitorData")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

pub fn parse_cookie_value<'a>(cookie: &'a str, name: &str) -> Option<&'a str> {
    cookie.split(';').find_map(|part| {
        let part = part.trim();
        let (k, v) = part.split_once('=')?;
        if k == name {
            Some(v)
        } else {
            None
        }
    })
}

/// `Authorization: SAPISIDHASH <ts>_<sha1("<ts> <SAPISID> <origin>")>`.
/// SimpMusic computes ts as epochSeconds/1000; the standard InnerTube
/// form (and what music.youtube.com itself sends) is epoch seconds.
/// We use epoch seconds.
pub fn sapisid_hash(cookie: &str, epoch_secs: i64) -> Option<String> {
    let sapisid = parse_cookie_value(cookie, "SAPISID")
        .or_else(|| parse_cookie_value(cookie, "__Secure-3PAPISID"))?;
    let mut h = Sha1::new();
    h.update(format!("{epoch_secs} {sapisid} {ORIGIN}").as_bytes());
    Some(format!("SAPISIDHASH {epoch_secs}_{:x}", h.finalize()))
}

/// Headers for an InnerTube POST, in SimpMusic's ytClient() order.
pub fn headers(session: Option<&Session>, epoch_secs: i64) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![
        ("Content-Type".into(), "application/json".into()),
        ("X-Goog-Api-Format-Version".into(), "1".into()),
        ("X-YouTube-Client-Name".into(), "1".into()),
        ("X-YouTube-Client-Version".into(), CLIENT_VERSION.into()),
        ("x-origin".into(), ORIGIN.into()),
        ("Referer".into(), format!("{ORIGIN}/")),
        ("User-Agent".into(), USER_AGENT.into()),
    ];
    if let Some(s) = session {
        out.push(("X-Goog-Authuser".into(), s.auth_user.to_string()));
        if let Some(pid) = &s.page_id {
            if !pid.is_empty() {
                out.push(("X-Goog-Pageid".into(), pid.clone()));
            }
        }
        out.push(("Cookie".into(), s.cookie.clone()));
        if let Some(auth) = sapisid_hash(&s.cookie, epoch_secs) {
            out.push(("Authorization".into(), auth));
        }
    }
    out
}

pub fn endpoint_url(endpoint: &str) -> String {
    format!("{BASE}/{endpoint}?prettyPrint=false&key={API_KEY}")
}

// ---------------------------------------------------------------- parsing

fn runs_text(v: &Value) -> String {
    match v.get("runs").and_then(|r| r.as_array()) {
        Some(runs) => runs
            .iter()
            .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join(""),
        None => v
            .get("simpleText")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string(),
    }
}

fn find_watch_video_id(v: &Value) -> Option<String> {
    // playlistItemData.videoId
    if let Some(id) = v
        .get("playlistItemData")
        .and_then(|p| p.get("videoId"))
        .and_then(|x| x.as_str())
    {
        return Some(id.to_string());
    }
    let candidates = [
        v.pointer("/navigationEndpoint/watchEndpoint/videoId"),
        v.pointer("/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId"),
    ];
    for c in candidates.into_iter().flatten() {
        if let Some(id) = c.as_str() {
            return Some(id.to_string());
        }
    }
    // flexColumns runs navigationEndpoint.watchEndpoint.videoId
    if let Some(cols) = v.get("flexColumns").and_then(|c| c.as_array()) {
        for col in cols {
            if let Some(runs) = col
                .pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs")
                .and_then(|r| r.as_array())
            {
                for run in runs {
                    if let Some(id) = run
                        .pointer("/navigationEndpoint/watchEndpoint/videoId")
                        .and_then(|x| x.as_str())
                    {
                        return Some(id.to_string());
                    }
                }
            }
        }
    }
    None
}


/// Album/playlist thumbnail URL from a renderer, exactly as the
/// server sent it (never rewritten/generated). Responsive items:
/// thumbnail.musicThumbnailRenderer; two-row items:
/// thumbnailRenderer.musicThumbnailRenderer. Picks the smallest image
/// at least 120px wide (enough for the cover; scaled down for rows),
/// else the largest available.
pub fn pick_thumbnail(v: &Value) -> Option<String> {
    let arrays = [
        v.pointer("/thumbnail/musicThumbnailRenderer/thumbnail/thumbnails"),
        v.pointer("/thumbnailRenderer/musicThumbnailRenderer/thumbnail/thumbnails"),
        v.pointer("/thumbnail/thumbnails"),
    ];
    for arr in arrays.into_iter().flatten() {
        let Some(items) = arr.as_array() else { continue };
        let mut cands: Vec<(i64, String)> = items
            .iter()
            .filter_map(|t| {
                let url = t.get("url")?.as_str()?.to_string();
                let w = t.get("width").and_then(|x| x.as_i64()).unwrap_or(0);
                Some((w, url))
            })
            .collect();
        if cands.is_empty() {
            continue;
        }
        cands.sort_by_key(|(w, _)| *w);
        let chosen = cands
            .iter()
            .find(|(w, _)| *w >= 120)
            .unwrap_or_else(|| cands.last().unwrap());
        return Some(chosen.1.clone());
    }
    None
}


fn flex_column_text(v: &Value, idx: usize) -> String {
    v.get("flexColumns")
        .and_then(|c| c.as_array())
        .and_then(|cols| cols.get(idx))
        .and_then(|col| col.pointer("/musicResponsiveListItemFlexColumnRenderer/text"))
        .map(runs_text)
        .unwrap_or_default()
}

fn is_duration(s: &str) -> bool {
    let parts: Vec<&str> = s.trim().split(':').collect();
    (parts.len() == 2 || parts.len() == 3)
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

fn parse_responsive_item(v: &Value) -> Option<ListItem> {
    let title = flex_column_text(v, 0);
    if title.is_empty() {
        return None;
    }
    let subtitle = flex_column_text(v, 1);
    // Playlist row: browse endpoint VL... and no watch endpoint.
    let browse_id = v
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(|x| x.as_str());
    if let Some(bid) = browse_id {
        if bid.starts_with("VL") {
            return Some(ListItem::Playlist(PlaylistEntry {
                browse_id: bid.to_string(),
                title,
                subtitle,
                thumbnail_url: pick_thumbnail(v),
            }));
        }
    }
    let video_id = find_watch_video_id(v)?;
    // Duration: fixedColumns, else last " • "-separated subtitle chunk.
    let mut duration = String::new();
    if let Some(cols) = v.get("fixedColumns").and_then(|c| c.as_array()) {
        for col in cols {
            if let Some(t) = col.pointer("/musicResponsiveListItemFixedColumnRenderer/text") {
                let txt = runs_text(t);
                if is_duration(&txt) {
                    duration = txt.trim().to_string();
                }
            }
        }
    }
    let mut artist = subtitle.clone();
    if duration.is_empty() {
        if let Some(last) = subtitle.rsplit(" • ").next() {
            if is_duration(last) {
                duration = last.trim().to_string();
                artist = subtitle
                    .rsplit_once(" • ")
                    .map(|(a, _)| a.to_string())
                    .unwrap_or_default();
            }
        }
    }
    // Subtitle often "Song • Artist • Album • 3:45": drop the type word.
    let artist = artist
        .split(" • ")
        .filter(|p| !matches!(*p, "Song" | "Video" | "Lagu" | "Episode"))
        .collect::<Vec<_>>()
        .join(" • ");
    Some(ListItem::Song(Song {
        video_id,
        title,
        artist,
        duration,
        thumbnail_url: pick_thumbnail(v),
    }))
}

fn parse_two_row_item(v: &Value) -> Option<ListItem> {
    let title = v.get("title").map(runs_text).unwrap_or_default();
    if title.is_empty() {
        return None;
    }
    let subtitle = v.get("subtitle").map(runs_text).unwrap_or_default();
    if let Some(bid) = v
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(|x| x.as_str())
    {
        if bid.starts_with("VL") {
            return Some(ListItem::Playlist(PlaylistEntry {
                browse_id: bid.to_string(),
                title,
                subtitle,
                thumbnail_url: pick_thumbnail(v),
            }));
        }
        // Albums/artists (MPRE..., UC...) are not openable in v1.
        return None;
    }
    if let Some(pid) = v
        .pointer("/navigationEndpoint/watchPlaylistEndpoint/playlistId")
        .and_then(|x| x.as_str())
    {
        return Some(ListItem::Playlist(PlaylistEntry {
            browse_id: format!("VL{pid}"),
            title,
            subtitle,
            thumbnail_url: pick_thumbnail(v),
        }));
    }
    if let Some(vid) = v
        .pointer("/navigationEndpoint/watchEndpoint/videoId")
        .and_then(|x| x.as_str())
    {
        return Some(ListItem::Song(Song {
            video_id: vid.to_string(),
            title,
            artist: subtitle,
            duration: String::new(),
            thumbnail_url: pick_thumbnail(v),
        }));
    }
    None
}

/// Items in exact server order. A playlist page's
/// musicPlaylistShelfRenderer contents ARE the playlist order, so when
/// a shelf exists only its contents are taken, in array order, with no
/// de-duplication (a song may legitimately repeat in a playlist).
/// Other pages (search, library) use a document-order walk
/// (serde_json preserve_order) with de-duplication.
fn parse_shelf_contents(contents: &[Value]) -> Vec<ListItem> {
    let mut out = Vec::new();
    for entry in contents {
        if let Some(item) = entry.get("musicResponsiveListItemRenderer") {
            if let Some(parsed) = parse_responsive_item(item) {
                out.push(parsed);
            }
        } else if let Some(item) = entry.get("musicTwoRowItemRenderer") {
            if let Some(parsed) = parse_two_row_item(item) {
                out.push(parsed);
            }
        }
        // continuationItemRenderer rows are paging markers, not songs.
    }
    out
}

pub fn parse_items(root: &Value) -> Vec<ListItem> {
    if let Some(shelf) = find_shelf(root) {
        if let Some(contents) = shelf.get("contents").and_then(|c| c.as_array()) {
            let out = parse_shelf_contents(contents);
            if !out.is_empty() {
                return out;
            }
        }
    }
    let mut out: Vec<ListItem> = Vec::new();
    fn walk(v: &Value, out: &mut Vec<ListItem>) {
        match v {
            Value::Object(map) => {
                if let Some(item) = map.get("musicResponsiveListItemRenderer") {
                    if let Some(parsed) = parse_responsive_item(item) {
                        if !out.contains(&parsed) {
                            out.push(parsed);
                        }
                    }
                    return; // do not descend into an item
                }
                if let Some(item) = map.get("musicTwoRowItemRenderer") {
                    if let Some(parsed) = parse_two_row_item(item) {
                        if !out.contains(&parsed) {
                            out.push(parsed);
                        }
                    }
                    return;
                }
                for child in map.values() {
                    walk(child, out);
                }
            }
            Value::Array(arr) => {
                for child in arr {
                    walk(child, out);
                }
            }
            _ => {}
        }
    }
    walk(root, &mut out);
    out
}

fn find_shelf(v: &Value) -> Option<&Value> {
    match v {
        Value::Object(map) => {
            if let Some(shelf) = map.get("musicPlaylistShelfRenderer") {
                return Some(shelf);
            }
            map.values().find_map(find_shelf)
        }
        Value::Array(arr) => arr.iter().find_map(find_shelf),
        _ => None,
    }
}

/// The playlist shelf of a browse page, located the way SimpMusic's
/// PlaylistParser.fromPlaylistToTrack does: first section of the
/// secondary contents (two-column) or of the first tab (single-column).
/// A document-order search is only a fallback, so a same-named shelf in
/// a recommendation area can never win over the real playlist shelf.
fn find_playlist_shelf(root: &Value) -> Option<&Value> {
    fn first_shelf_in_sections(sections: Option<&Value>) -> Option<&Value> {
        sections?
            .as_array()?
            .iter()
            .find_map(|s| s.get("musicPlaylistShelfRenderer"))
    }
    let two_col = root.pointer("/contents/twoColumnBrowseResultsRenderer");
    if let Some(shelf) = first_shelf_in_sections(
        two_col.and_then(|t| t.pointer("/secondaryContents/sectionListRenderer/contents")),
    ) {
        return Some(shelf);
    }
    for tabs in [
        root.pointer("/contents/singleColumnBrowseResultsRenderer/tabs"),
        two_col.and_then(|t| t.get("tabs")),
    ] {
        if let Some(shelf) = first_shelf_in_sections(
            tabs.and_then(|t| t.pointer("/0/tabRenderer/content/sectionListRenderer/contents")),
        ) {
            return Some(shelf);
        }
    }
    find_shelf(root)
}

/// Rows of one appendContinuationItemsAction (the current continuation
/// shape), if the response carries one.
fn append_continuation_items(root: &Value) -> Option<&Vec<Value>> {
    root.get("onResponseReceivedActions")?
        .as_array()?
        .iter()
        .find_map(|a| {
            a.pointer("/appendContinuationItemsAction/continuationItems")
                .and_then(|c| c.as_array())
        })
}

/// Items of a playlist page/continuation ONLY: the
/// musicPlaylistShelfRenderer contents, its
/// musicPlaylistShelfContinuation, or an appendContinuationItemsAction.
/// Recommendation/related shelves in the same response are ignored,
/// whatever renderer they use; there is deliberately no generic-walk
/// fallback, so foreign songs can never leak into a playlist.
pub fn parse_playlist_items(root: &Value) -> Vec<ListItem> {
    if let Some(shelf) = find_playlist_shelf(root) {
        if let Some(contents) = shelf.get("contents").and_then(|c| c.as_array()) {
            return parse_shelf_contents(contents);
        }
    }
    if let Some(contents) = root
        .pointer("/continuationContents/musicPlaylistShelfContinuation/contents")
        .and_then(|c| c.as_array())
    {
        return parse_shelf_contents(contents);
    }
    if let Some(items) = append_continuation_items(root) {
        return parse_shelf_contents(items);
    }
    Vec::new()
}

fn continuation_token_in_rows(rows: &[Value]) -> Option<String> {
    rows.iter().rev().find_map(|row| {
        row.pointer("/continuationItemRenderer/continuationEndpoint/continuationCommand/token")
            .and_then(|t| t.as_str())
            .map(|t| t.to_string())
    })
}

fn continuation_token_in_continuations(owner: &Value) -> Option<String> {
    owner
        .get("continuations")?
        .as_array()?
        .iter()
        .find_map(|c| {
            c.pointer("/nextContinuationData/continuation")
                .and_then(|t| t.as_str())
                .map(|t| t.to_string())
        })
}

/// Continuation token of the playlist shelf ONLY (its last row marker
/// or its own continuations list, mirroring SimpMusic's
/// getPlaylistContinuation). Tokens belonging to recommendation or
/// other shelves in the same response are never followed — following
/// one appends foreign songs behind the playlist.
pub fn find_playlist_continuation(root: &Value) -> Option<String> {
    if let Some(shelf) = find_playlist_shelf(root) {
        if let Some(contents) = shelf.get("contents").and_then(|c| c.as_array()) {
            if let Some(tok) = continuation_token_in_rows(contents) {
                return Some(tok);
            }
        }
        if let Some(tok) = continuation_token_in_continuations(shelf) {
            return Some(tok);
        }
        // Older shape (also in SimpMusic): the token sits on the
        // section list that holds the playlist shelf. Tokens inside
        // other shelves' rows are still never followed; a playlist
        // shelf without any of these tokens simply ends here.
        for section_list in [
            root.pointer(
                "/contents/twoColumnBrowseResultsRenderer/secondaryContents/sectionListRenderer",
            ),
            root.pointer(
                "/contents/singleColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer",
            ),
            root.pointer(
                "/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/sectionListRenderer",
            ),
        ] {
            if let Some(tok) = section_list.and_then(continuation_token_in_continuations) {
                return Some(tok);
            }
        }
        return None;
    }
    if let Some(cont) = root.pointer("/continuationContents/musicPlaylistShelfContinuation") {
        if let Some(contents) = cont.get("contents").and_then(|c| c.as_array()) {
            if let Some(tok) = continuation_token_in_rows(contents) {
                return Some(tok);
            }
        }
        return continuation_token_in_continuations(cont);
    }
    if let Some(items) = append_continuation_items(root) {
        return continuation_token_in_rows(items);
    }
    None
}

/// Append a continuation page behind the items already shown, in
/// order, without de-duplication or re-sorting.
pub fn append_items(dst: &mut Vec<ListItem>, page: Vec<ListItem>) {
    dst.extend(page);
}

pub fn parse_songs(root: &Value) -> Vec<Song> {
    parse_items(root)
        .into_iter()
        .filter_map(|i| match i {
            ListItem::Song(s) => Some(s),
            _ => None,
        })
        .collect()
}

/// Continuation token for browse paging, if present.
pub fn find_continuation(root: &Value) -> Option<String> {
    fn walk(v: &Value) -> Option<String> {
        match v {
            Value::Object(map) => {
                if let Some(tok) = map
                    .get("continuationItemRenderer")
                    .and_then(|c| c.pointer("/continuationEndpoint/continuationCommand/token"))
                    .and_then(|t| t.as_str())
                {
                    return Some(tok.to_string());
                }
                if let Some(tok) = map
                    .get("nextContinuationData")
                    .and_then(|c| c.get("continuation"))
                    .and_then(|t| t.as_str())
                {
                    return Some(tok.to_string());
                }
                map.values().find_map(walk)
            }
            Value::Array(arr) => arr.iter().find_map(walk),
            _ => None,
        }
    }
    walk(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sapisid_hash_matches_known_vector() {
        // sha1("1700000000 abc https://music.youtube.com")
        let cookie = "SAPISID=abc; __Secure-3PAPISID=xyz; SID=q";
        let h = sapisid_hash(cookie, 1_700_000_000).unwrap();
        let mut expect = Sha1::new();
        expect.update(b"1700000000 abc https://music.youtube.com");
        assert_eq!(h, format!("SAPISIDHASH 1700000000_{:x}", expect.finalize()));
        assert!(sapisid_hash("SID=q", 1).is_none());
        // Falls back to __Secure-3PAPISID.
        assert!(sapisid_hash("__Secure-3PAPISID=xyz", 1).is_some());
    }

    #[test]
    fn parse_search_fixture() {
        let v: Value = serde_json::json!({"contents":[{"musicShelfRenderer":{"contents":[
          {"musicResponsiveListItemRenderer":{
             "flexColumns":[
               {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[
                 {"text":"Judul Lagu","navigationEndpoint":{"watchEndpoint":{"videoId":"abc123"}}}]}}},
               {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[
                 {"text":"Song"},{"text":" • "},{"text":"Artis"},{"text":" • "},{"text":"3:45"}]}}}
             ],
             "thumbnail":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[
                {"url":"https://lh3.googleusercontent.com/abc=w60-h60-l90-rj","width":60,"height":60},
                {"url":"https://lh3.googleusercontent.com/abc=w226-h226-l90-rj","width":226,"height":226}]}}},
             "playlistItemData":{"videoId":"abc123"}}}
        ]}}]});
        let songs = parse_songs(&v);
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].video_id, "abc123");
        assert_eq!(songs[0].title, "Judul Lagu");
        assert_eq!(songs[0].artist, "Artis");
        assert_eq!(songs[0].duration, "3:45");
        assert_eq!(
            songs[0].thumbnail_url.as_deref(),
            Some("https://lh3.googleusercontent.com/abc=w226-h226-l90-rj")
        );
    }

    #[test]
    fn lyrics_tab_and_text_parse() {
        let next: Value = serde_json::json!({"tabs":[
          {"tabRenderer":{"title":"Berikutnya"}},
          {"tabRenderer":{"title":"Lirik","endpoint":{"browseEndpoint":{"browseId":"MPLYabc"}}}},
          {"tabRenderer":{"title":"Terkait","endpoint":{"browseEndpoint":{"browseId":"MPTRabc"}}}}
        ]});
        assert_eq!(find_lyrics_browse_id(&next).as_deref(), Some("MPLYabc"));
        let page: Value = serde_json::json!({"contents":[{"musicDescriptionShelfRenderer":{
          "description":{"runs":[{"text":"Baris satu\nBaris dua"}]},
          "footer":{"runs":[{"text":"Sumber: Musixmatch"}]}
        }}]});
        let (text, footer) = parse_lyrics(&page).unwrap();
        assert_eq!(text, "Baris satu\nBaris dua");
        assert_eq!(footer.as_deref(), Some("Sumber: Musixmatch"));
        assert!(parse_lyrics(&serde_json::json!({"x":1})).is_none());
    }

    #[test]
    fn thumbnail_absent_is_none() {
        let v: Value = serde_json::json!({"title":{"runs":[{"text":"X"}]}});
        assert!(pick_thumbnail(&v).is_none());
    }

    #[test]
    fn parse_playlist_fixture() {
        let v: Value = serde_json::from_str(
            r#"{"contents":[{"musicTwoRowItemRenderer":{
                 "title":{"runs":[{"text":"Playlistku"}]},
                 "subtitle":{"runs":[{"text":"12 lagu"}]},
                 "thumbnailRenderer":{"musicThumbnailRenderer":{"thumbnail":{"thumbnails":[
                    {"url":"https://lh3.googleusercontent.com/pl=w60-h60","width":60,"height":60}]}}},
                 "navigationEndpoint":{"browseEndpoint":{"browseId":"VLPLxyz"}}}},
               {"musicResponsiveListItemRenderer":{
                 "flexColumns":[
                   {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Lagu A"}]}}},
                   {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Artis A"}]}}}
                 ],
                 "fixedColumns":[
                   {"musicResponsiveListItemFixedColumnRenderer":{"text":{"runs":[{"text":"4:01"}]}}}
                 ],
                 "playlistItemData":{"videoId":"vidA"}}}]}"#,
        )
        .unwrap();
        let items = parse_items(&v);
        assert_eq!(items.len(), 2);
        match &items[0] {
            ListItem::Playlist(p) => {
                assert_eq!(p.browse_id, "VLPLxyz");
                // URL exactly as the server sent it.
                assert_eq!(
                    p.thumbnail_url.as_deref(),
                    Some("https://lh3.googleusercontent.com/pl=w60-h60")
                );
            }
            other => panic!("expected playlist, got {other:?}"),
        }
        match &items[1] {
            ListItem::Song(s) => {
                assert_eq!(s.duration, "4:01");
                assert_eq!(s.artist, "Artis A");
            }
            other => panic!("expected song, got {other:?}"),
        }
    }

    fn shelf_song(title: &str, vid: &str) -> Value {
        serde_json::json!({"musicResponsiveListItemRenderer":{
            "flexColumns":[
              {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":title}]}}},
              {"musicResponsiveListItemFlexColumnRenderer":{"text":{"runs":[{"text":"Artis"}]}}}
            ],
            "playlistItemData":{"videoId":vid}}})
    }

    #[test]
    fn playlist_order_is_server_order_not_alphabetical() {
        // Z, A, M on purpose: output must stay Z, A, M (and a repeat
        // of A stays, playlists may contain the same song twice).
        let v = serde_json::json!({"contents":[{"musicPlaylistShelfRenderer":{"contents":[
            shelf_song("Zebra", "vZ"),
            shelf_song("Alpha", "vA"),
            shelf_song("Mango", "vM"),
            shelf_song("Alpha", "vA")
        ]}}]});
        let titles: Vec<String> = parse_items(&v)
            .iter()
            .map(|i| match i {
                ListItem::Song(s) => s.title.clone(),
                ListItem::Playlist(p) => p.title.clone(),
            })
            .collect();
        assert_eq!(titles, ["Zebra", "Alpha", "Mango", "Alpha"]);
    }

    fn titles(items: &[ListItem]) -> Vec<String> {
        items
            .iter()
            .map(|i| match i {
                ListItem::Song(s) => s.title.clone(),
                ListItem::Playlist(p) => p.title.clone(),
            })
            .collect()
    }

    #[test]
    fn playlist_ignores_recommendation_shelf_and_its_continuation() {
        // Live bug: playlist ended at its 2nd song, then songs from a
        // recommendation shelf were appended behind it. The page below
        // mirrors that: playlist shelf (2 songs, no continuation of
        // its own) followed by a recommendation shelf (3 songs plus
        // its own continuation marker).
        let v = serde_json::json!({"contents":{"twoColumnBrowseResultsRenderer":{
            "secondaryContents":{"sectionListRenderer":{"contents":[
                {"musicPlaylistShelfRenderer":{"contents":[
                    shelf_song("Masalah Masa Depan", "v1"),
                    shelf_song("Rindu Aku Rindu Kamu", "v2")
                ]}},
                {"musicShelfRenderer":{"title":{"runs":[{"text":"Mungkin kamu suka"}]},
                 "contents":[
                    shelf_song("I Wanna Be Yours", "v3"),
                    shelf_song("not askin 4 much", "v4"),
                    shelf_song("Wish You Were Here", "v5"),
                    {"continuationItemRenderer":{"continuationEndpoint":
                        {"continuationCommand":{"token":"REC_TOKEN"}}}}
                ]}},
                {"musicCarouselShelfRenderer":{"contents":[
                    shelf_song("Lagu Carousel", "v6")
                ]}}
            ]}}
        }}});
        assert_eq!(
            titles(&parse_playlist_items(&v)),
            ["Masalah Masa Depan", "Rindu Aku Rindu Kamu"]
        );
        // The recommendation shelf's token must never be followed.
        assert_eq!(find_playlist_continuation(&v), None);
    }

    #[test]
    fn playlist_continuation_comes_from_playlist_shelf_only() {
        // Playlist shelf carries its own marker row; a recommendation
        // shelf after it carries a different one. Only the playlist
        // token may be returned, and the continuation page (both the
        // musicPlaylistShelfContinuation and the current
        // appendContinuationItemsAction shapes) appends in order.
        let page1 = serde_json::json!({"contents":[
            {"musicPlaylistShelfRenderer":{"contents":[
                shelf_song("Zebra", "vZ"),
                shelf_song("Alpha", "vA"),
                {"continuationItemRenderer":{"continuationEndpoint":
                    {"continuationCommand":{"token":"PLAYLIST_TOKEN"}}}}
            ]}},
            {"musicShelfRenderer":{"contents":[
                shelf_song("Rekomendasi", "vR"),
                {"continuationItemRenderer":{"continuationEndpoint":
                    {"continuationCommand":{"token":"REC_TOKEN"}}}}
            ]}}
        ]});
        assert_eq!(titles(&parse_playlist_items(&page1)), ["Zebra", "Alpha"]);
        assert_eq!(
            find_playlist_continuation(&page1).as_deref(),
            Some("PLAYLIST_TOKEN")
        );

        let mut all = parse_playlist_items(&page1);
        let page2 = parse_playlist_items(&serde_json::json!({"continuationContents":
            {"musicPlaylistShelfContinuation":{"contents":[
                shelf_song("Mango", "vM"), shelf_song("Beta", "vB")]}}}));
        append_items(&mut all, page2);
        assert_eq!(titles(&all), ["Zebra", "Alpha", "Mango", "Beta"]);

        let page3 = serde_json::json!({"onResponseReceivedActions":[
            {"appendContinuationItemsAction":{"continuationItems":[
                shelf_song("Gamma", "vG"),
                {"continuationItemRenderer":{"continuationEndpoint":
                    {"continuationCommand":{"token":"NEXT_TOKEN"}}}}
            ]}}]});
        assert_eq!(titles(&parse_playlist_items(&page3)), ["Gamma"]);
        assert_eq!(
            find_playlist_continuation(&page3).as_deref(),
            Some("NEXT_TOKEN")
        );
    }

    #[test]
    fn continuation_appends_in_order() {
        let page1 = parse_items(&serde_json::json!({"contents":[
            {"musicPlaylistShelfRenderer":{"contents":[
                shelf_song("Zebra", "vZ"), shelf_song("Alpha", "vA")]}}]}));
        let page2 = parse_items(&serde_json::json!({"continuationContents":
            {"musicPlaylistShelfContinuation":{"contents":[
                shelf_song("Mango", "vM"), shelf_song("Beta", "vB")]}}}));
        let mut all = page1;
        append_items(&mut all, page2);
        let titles: Vec<String> = all
            .iter()
            .map(|i| match i {
                ListItem::Song(s) => s.title.clone(),
                ListItem::Playlist(p) => p.title.clone(),
            })
            .collect();
        assert_eq!(titles, ["Zebra", "Alpha", "Mango", "Beta"]);
    }
}
