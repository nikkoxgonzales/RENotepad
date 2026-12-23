//! Rules of what is kept: encodings, the session, settings lists, messages, closed tabs.

use super::{check, same, w, Case, Rng};
use crate::encoding::{self, Encoding};
use crate::session::{self, SessionSnapshot, SessionTab, SplitSnap, TabState};
use crate::{closed_tabs, ipc, settings};
use std::time::{Duration, UNIX_EPOCH};

const ENCODINGS: [Encoding; 5] = [Encoding::Ansi, Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Utf8, Encoding::Utf8Bom];

/// UTF-16 files: any units, also half a surrogate pair, and any bytes in pairs.
#[test]
fn prop_utf16_files_keep_each_byte() {
    let mut rng = Rng::new(0x3000_0000);
    for _ in 0..2000 {
        let units: Vec<u16> = (0..rng.usize(40)).map(|_| *rng.pick(&[0u16, 10, 13, 97, 0xD83D, 0xDE00, 0xFFFE, 0xFEFF, 0x4E00])).collect();
        for enc in [Encoding::Utf16Le, Encoding::Utf16Be] {
            let bytes = encoding::encode(&units, enc, false).unwrap();
            assert_eq!(encoding::decode(&bytes, enc), units, "{enc:?}");
            assert_eq!(encoding::detect(&bytes), enc);
            assert_eq!(encoding::encode(&encoding::decode(&bytes, enc), enc, false).unwrap(), bytes);
        }
    }
}

#[test]
fn prop_a_file_keeps_its_bytes_when_it_is_read_and_saved() {
    check(0x3001_0000, 2000, &["a", "\u{E9}", "\u{65E5}", "\u{1F600}", "\u{FEFF}", "\r\n", "\0", " "], 60, 1, |c| {
        let text = c.text();
        for (enc, start) in [(Encoding::Utf8, ""), (Encoding::Utf8Bom, "\u{FEFF}")] {
            // Without a mark, a first U+FEFF is the mark: the detector says so.
            if enc == Encoding::Utf8 && text.starts_with('\u{FEFF}') {
                continue;
            }
            let bytes = [start.as_bytes(), text.as_bytes()].concat();
            same("bytes", &encoding::encode(&encoding::decode(&bytes, enc), enc, false).unwrap(), &bytes)?;
        }
        Ok(())
    });
}

#[test]
fn prop_any_bytes_open() {
    let mut rng = Rng::new(0x3002_0000);
    for _ in 0..3000 {
        let bytes: Vec<u8> = (0..rng.usize(200)).map(|_| *rng.pick(&[0u8, 10, 13, b'a', b'b', 0x80, 0xC3, 0xA9, 0xEF, 0xBB, 0xBF, 0xFE, 0xFF, 0xF0])).collect();
        let enc = encoding::detect(&bytes);
        let t = encoding::decode(&bytes, enc);
        assert!(t.len() <= bytes.len(), "{enc:?}: {} units from {} bytes", t.len(), bytes.len());
        if enc == Encoding::Utf8 {
            assert!(std::str::from_utf8(&bytes).is_ok());
        }
    }
}

const NAMES: &[&str] = &["C:\\", "a", "\\", "\t", "\n", "\r", "\\n", "\\t", " ", "\u{E9}", "\u{1F600}", "=", ";", ",", "\u{85}", "\u{2028}"];

#[test]
fn prop_a_kept_field_is_one_line_and_comes_back() {
    check(0x3003_0000, 3000, NAMES, 20, 0, |c| {
        let s = c.text();
        let kept = session::escape_field(&s);
        ensure!(!kept.contains(['\t', '\n', '\r']), "{kept:?}");
        same("field", &session::unescape_field(&kept), &s)?;
        let _ = session::unescape_field(&s); // damaged text does not panic
        // The list codec: items with a tab between them (portable.rs).
        let list: Vec<String> = c.atoms.chunks(3).map(|a| a.concat()).collect();
        let line = list.iter().map(|s| session::escape_field(s)).collect::<Vec<_>>().join("\t");
        let back: Vec<String> = line.split('\t').filter(|s| !s.is_empty()).map(session::unescape_field).collect();
        same("list", &back, &list)
    });
}

/// A session from the numbers and the text of the case.
fn snapshot(c: &Case) -> SessionSnapshot {
    let tabs: Vec<SessionTab> = (0..1 + c.n(0) % 4)
        .map(|k| {
            let n = |i: usize| c.n(1 + (k * 7 + i) % 20);
            let caret = n(0);
            SessionTab {
                id: k as u64 + 1,
                path: (n(1) % 3 > 0 && !c.atoms.is_empty()).then(|| c.text()),
                modified: n(2) % 2 == 1,
                encoding: ENCODINGS[n(3) % 5],
                caret,
                sel_end: caret + n(4) % 9,
                first_visible_line: n(5),
                buffer_file: (n(2) % 2 == 1).then(|| session::buffer_filename(k as u64 + 1)),
                stamp: (n(6) % 2 == 1).then(|| (UNIX_EPOCH + Duration::from_nanos(n(5) as u64 * 1_000_000_700), n(6) as u64)),
                view: TabState {
                    zoom: (n(3) % 2 == 1).then(|| settings::ZOOM_MIN + n(4) as i32 % (settings::ZOOM_MAX - settings::ZOOM_MIN + 1)),
                    bookmarks: (0..n(5) % 4).map(|b| b * 3 + n(6) % 7).collect(),
                    follow_tail: n(0) % 2 == 1,
                    preview: n(1) % 2 == 1,
                    table: ["", "1;-2;0=80,3=120"][n(2) % 2].into(),
                },
            }
        })
        .collect();
    let split = (tabs.len() > 1 && c.n(3) % 2 == 1).then(|| SplitSnap { mode: "columns".into(), panes: vec![0, 1], active_pane: c.n(4) % 2, ratios: vec![5000, -1, -1, 2000, 5000] });
    SessionSnapshot { active_tab: c.n(2) % tabs.len(), tabs, split }
}

#[test]
fn prop_a_session_comes_back_equal() {
    check(0x3004_0000, 3000, NAMES, 12, 21, |c| {
        let s = snapshot(c);
        let text = session::serialize_snapshot(&s);
        same("session", &session::parse_snapshot(&text), &Some(s))
    });
}

/// A damaged session file gives a session that is safe to use, or none.
#[test]
fn prop_a_damaged_session_is_safe_or_nothing() {
    check(0x3005_0000, 4000, NAMES, 12, 26, |c| {
        let mut text: Vec<char> = session::serialize_snapshot(&snapshot(c)).chars().collect();
        for k in 21..26 {
            let at = c.n(k) % (text.len() + 1);
            match c.n(k) / 7 % 4 {
                0 => text.truncate(at.max(text.len() / 2)),
                1 if at < text.len() => {
                    text.remove(at);
                }
                2 => text.insert(at, ['\t', '\n', '9', '-', '\\', '\u{FFFD}', '='][c.n(k) % 7]),
                _ if at + 1 < text.len() => text.swap(at, at + 1),
                _ => {}
            }
        }
        let Some(s) = session::parse_snapshot(&text.into_iter().collect::<String>()) else { return Ok(()) };
        ensure!(s.active_tab < s.tabs.len(), "active tab {} of {}", s.active_tab, s.tabs.len());
        for t in &s.tabs {
            ensure!(t.view.zoom.is_none_or(|z| (settings::ZOOM_MIN..=settings::ZOOM_MAX).contains(&z)), "zoom {:?}", t.view.zoom);
            ensure!(t.buffer_file.as_deref().is_none_or(|b| b.starts_with("tab_") && b.ends_with(".utf8") && !b.contains(['/', '\\'])), "buffer {:?}", t.buffer_file);
        }
        // What was read is a normal session: it comes back equal from now on.
        same("again", &session::parse_snapshot(&session::serialize_snapshot(&s)).map(|b| b.tabs.len()), &Some(s.tabs.len()))
    });
}

/// Windows that ended without a close, some with a draft that another program holds.
/// Each draft comes back one time: at the first start, or at the next one when it was held.
#[test]
fn prop_each_draft_of_a_dead_window_comes_back_one_time() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = std::env::temp_dir().join(format!("renotepad-drafts-{}", std::process::id()));
    check(0x300D_0000, 25, &[], 0, 5, |c| {
        let _ = std::fs::remove_dir_all(&root);
        let (dead, first, second) = (3_000_000_000u32, 3_100_000_000u32, 3_200_000_000u32);
        let windows = 1 + c.n(0) % 3;
        let mut held = Vec::new();
        let mut want: Vec<String> = Vec::new();
        for win in 0..windows {
            let dir = session::process_session_dir(&root, dead + win as u32);
            let mut s = SessionSnapshot::default();
            let mut drafts = Vec::new();
            for id in 1..=1 + (c.n(1) >> win) as u64 % 3 {
                let name = session::buffer_filename(id);
                s.tabs.push(SessionTab {
                    id, path: None, modified: true, encoding: Encoding::Utf8, caret: 0, sel_end: 0, first_visible_line: 0,
                    buffer_file: Some(name.clone()), stamp: None, view: TabState::default(),
                });
                want.push(format!("draft {win}.{id}"));
                drafts.push((name, format!("draft {win}.{id}")));
            }
            session::save_snapshot_to(&dir, &s, &drafts).map_err(|e| e.to_string())?;
            if c.n(2) >> win & 1 == 1 {
                let name = &drafts[c.n(3) % drafts.len()].0;
                held.push(std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join(name)).map_err(|e| e.to_string())?);
            }
        }
        let mut got = Vec::new();
        let mut take = |pid: u32, alive: u32| {
            let dir = session::process_session_dir(&root, pid);
            if let Some(s) = session::adopt_orphaned_sessions(&root, pid, |p| p == alive) {
                got.extend(s.tabs.iter().filter_map(|t| session::read_buffer(&dir, t.buffer_file.as_deref()?)));
            }
        };
        take(first, first);
        drop(held);
        take(second, first);
        got.sort();
        same("drafts", &got, &want)
    });
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn prop_files_sent_to_the_open_window_arrive_whole_or_not_at_all() {
    check(0x3006_0000, 2000, &["C:\\a.txt", "\u{E9}", "\u{1F600}", " ", "x"], 8, 3, |c| {
        let paths: Vec<String> = c.atoms.chunks(2).map(|a| a.concat()).collect();
        let p = ipc::OpenFilesPayload { force_ansi: c.n(0) % 2 == 1, force_unicode: c.n(0) % 3 == 1, paths };
        let bytes = ipc::encode_payload(&p);
        same("payload", &ipc::decode_payload(&bytes), &(!p.paths.is_empty()).then(|| p.clone()))?;
        same("cut", &ipc::decode_payload(&bytes[..c.n(1) % bytes.len()]), &None)?;
        let mut bad = bytes.clone();
        let at = c.n(1) % bad.len();
        bad[at] ^= (1 + c.n(2) % 255) as u8;
        let _ = ipc::decode_payload(&bad); // no panic
        Ok(())
    });
}

/// Judge: move an item in a list, and look where each one is.
#[test]
fn prop_tab_places_follow_a_moved_tab() {
    check(0x3007_0000, 2000, &[], 0, 3, |c| {
        let len = 1 + c.n(0) % 12;
        let (from, to) = (c.n(1) % len, c.n(2) % len);
        let mut tabs: Vec<usize> = (0..len).collect();
        let t = tabs.remove(from);
        tabs.insert(to, t);
        for old in 0..len {
            same("place", &tabs[closed_tabs::index_after_move(old, from, to)], &old)?;
        }
        Ok(())
    });
}

#[test]
fn prop_a_reopened_tab_gets_one_pane_and_the_others_stay() {
    check(0x3008_0000, 2000, &[], 0, 8, |c| {
        let mut panes: Vec<usize> = Vec::new();
        for k in 0..c.n(0) % 5 {
            if !panes.contains(&(c.n(k + 3) % 9)) {
                panes.push(c.n(k + 3) % 9);
            }
        }
        let opened = c.n(1) % 9;
        let others: Vec<usize> = panes.iter().copied().filter(|&t| t != opened).collect();
        let (got, at) = closed_tabs::reinsert_pane(panes, opened, c.n(2) % 6, 4);
        same("its pane", &got.get(at), &Some(&opened))?;
        ensure!(got.len() <= 4, "{got:?}");
        same("one time", &got.iter().filter(|&&t| t == opened).count(), &1)?;
        let left: Vec<usize> = got.into_iter().filter(|&t| t != opened).collect();
        ensure!(left == others || (others.len() == 4 && left.len() == 3 && left.iter().all(|t| others.contains(t))), "{others:?} became {left:?}");
        Ok(())
    });
}

#[test]
fn prop_the_utf8_length_equals_the_encoded_length() {
    let mut rng = Rng::new(0x3009_0000);
    for _ in 0..2000 {
        let t: Vec<u16> = (0..rng.usize(30)).map(|_| *rng.pick(&[97u16, 0xE9, 0x65E5, 0xD83D, 0xDE00, 0])).collect();
        assert_eq!(closed_tabs::utf8_len(&t), String::from_utf16_lossy(&t).len(), "{t:?}");
    }
}

#[test]
fn prop_the_recent_list_is_short_and_has_no_file_twice() {
    check(0x300A_0000, 2000, &["a.txt", "A.TXT", "b.md", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"], 30, 1, |c| {
        let all: Vec<String> = c.atoms.iter().map(|s| s.to_string()).collect();
        let (first, then) = all.split_at(c.n(0) % (all.len() + 1));
        let got = settings::merge_recent(first, then);
        let mut want: Vec<String> = Vec::new();
        for p in &all {
            if !want.iter().any(|o| o.to_lowercase() == p.to_lowercase()) {
                want.push(p.clone());
            }
        }
        want.truncate(settings::RECENT_MAX);
        same("recent", &got, &want)
    });
}

/// A save as ANSI turned U+0101 into a, and other letters into near ones, with no question.
#[test]
fn prop_an_ansi_save_without_a_question_loses_no_letter() {
    check(0x300C_0000, 1500, &["a", "\u{E9}", "\u{101}", "\u{141}", "\u{221E}", "\u{2212}", "\u{FF21}", "\u{4E2D}", "\u{1F600}", "\r\n"], 6, 0, |c| {
        let t = c.units();
        let asked = encoding::encode(&t, Encoding::Ansi, true).unwrap();
        same("a text and its bytes", &asked.is_empty(), &t.is_empty())?;
        let Ok(bytes) = encoding::encode(&t, Encoding::Ansi, false) else { return Ok(()) };
        same("text", &encoding::decode(&bytes, Encoding::Ansi), &t)
    });
}

/// ASCII is in every ANSI code page, so such a text never brings the question.
#[test]
fn prop_ansi_text_that_fits_the_code_page_is_kept() {
    check(0x300B_0000, 1000, &["a", "Z", "0", " ", "\r\n", "~", "\t"], 40, 0, |c| {
        let t = w(&c.text());
        let bytes = encoding::encode(&t, Encoding::Ansi, false).map_err(|()| "refused")?;
        same("text", &encoding::decode(&bytes, Encoding::Ansi), &t)
    });
}
