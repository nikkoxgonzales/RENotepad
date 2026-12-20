//! Where View › Show whitespace puts its marks: a faint arrow over each tab
//! and a faint middle dot over each space, in one visual line of the editor.
//! Pure geometry; `app/paint.rs` measures the font and draws.

/// The marks of one visual line, appended to `out` as (is_tab, left, right) in
/// pixels. `adv[i]` is the advance of `line[i]` (not read for a tab). `x0` is the x
/// of the line start, `tab_px` the distance between two tab stops: a tab ends
/// at the next stop from the line start, as the editor draws it.
pub fn marks(line: &[u16], adv: &[i32], x0: i32, tab_px: i32, out: &mut Vec<(bool, i32, i32)>) {
    let tab_px = tab_px.max(1);
    let mut x = x0;
    for (i, &c) in line.iter().enumerate() {
        if c == 9 {
            let next = x0 + ((x - x0).div_euclid(tab_px) + 1) * tab_px;
            out.push((true, x, next));
            x = next;
        } else {
            let w = adv.get(i).copied().unwrap_or(0);
            if c == 32 {
                out.push((false, x, x + w));
            }
            x += w;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str, tab_cols: i32, x0: i32) -> Vec<(bool, i32, i32)> {
        let line: Vec<u16> = s.encode_utf16().collect();
        let adv = vec![8; line.len()]; // a monospace font, 8 px a column
        let mut out = Vec::new();
        marks(&line, &adv, x0, tab_cols * 8, &mut out);
        out
    }

    #[test]
    fn a_tab_reaches_the_next_stop_at_widths_2_4_8() {
        assert_eq!(at("\tA", 2, 0), vec![(true, 0, 16)]);
        assert_eq!(at("\tA", 4, 0), vec![(true, 0, 32)]);
        assert_eq!(at("\tA", 8, 0), vec![(true, 0, 64)]);
        // After 2 columns of text.
        assert_eq!(at("ab\tc", 2, 0), vec![(true, 16, 32)]);
        assert_eq!(at("ab\tc", 4, 0), vec![(true, 16, 32)]);
        assert_eq!(at("ab\tc", 8, 0), vec![(true, 16, 64)]);
        // A tab at a stop goes to the next one.
        assert_eq!(at("abcd\t", 4, 0), vec![(true, 32, 64)]);
        assert_eq!(at("\t\t", 2, 0), vec![(true, 0, 16), (true, 16, 32)]);
    }

    #[test]
    fn spaces_get_one_cell_each_and_follow_the_scroll() {
        assert_eq!(at("a b", 4, 0), vec![(false, 8, 16)]);
        assert_eq!(at("  \tx", 4, 0), vec![(false, 0, 8), (false, 8, 16), (true, 16, 32)]);
        // Scrolled 40 px to the left: the same stops, from the line start.
        assert_eq!(at(" \t", 8, -40), vec![(false, -40, -32), (true, -32, 24)]);
        assert!(at("abc", 4, 0).is_empty());
    }
}
