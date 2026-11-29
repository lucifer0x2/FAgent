use unicode_segmentation::UnicodeSegmentation;

/// Exact renderer pre-line wrapping: CR normalization; only TAB/FF/VT/ASCII SPACE
/// collapse. NBSP, narrow NBSP, WJ and BOM glue the entire word even when overfull.
pub fn wrap_text(text: &str, mut fits: impl FnMut(&str) -> bool) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = Vec::new();
    for paragraph in normalized.split('\n') {
        let mut line = String::new();
        for word in paragraph
            .split(['\t', '\u{000c}', '\u{000b}', ' '])
            .filter(|w| !w.is_empty())
        {
            let next = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if fits(&next) {
                line = next;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            if fits(word) || word.contains(['\u{00a0}', '\u{202f}', '\u{2060}', '\u{feff}']) {
                line = word.to_owned();
                continue;
            }
            for grapheme in word.graphemes(true) {
                if !line.is_empty() && !fits(&format!("{line}{grapheme}")) {
                    lines.push(std::mem::take(&mut line));
                }
                line.push_str(grapheme);
            }
        }
        lines.push(line);
    }
    lines
}

/// The last kept line of a `maxLines` cut, ended with `marker`: the longest grapheme prefix
/// whose trimmed text plus marker `fits` (the marker alone when nothing does). Trailing
/// whitespace, NBSP included, never precedes the marker; clusters are never split.
/// Gallops down from the whole line, then bisects, so a long overfull glued word costs
/// O(log n) `fits` calls; the result is the first fit from the end while widths grow
/// with the prefix.
pub fn ellipsize(line: &str, marker: &str, mut fits: impl FnMut(&str) -> bool) -> String {
    let line = line.trim_end();
    let ends: Vec<usize> = line
        .grapheme_indices(true)
        .map(|(start, g)| start + g.len())
        .collect();
    let candidate = |kept: usize| {
        let text = match kept {
            0 => "",
            k => line[..ends[k - 1]].trim_end(),
        };
        format!("{text}{marker}")
    };
    let mut fits_at = |kept: usize| kept == 0 || fits(&candidate(kept));
    let all = ends.len();
    if fits_at(all) {
        return candidate(all);
    }
    let (mut overfull, mut step) = (all, 1);
    let mut fit = loop {
        let kept = all.saturating_sub(step);
        if fits_at(kept) {
            break kept;
        }
        overfull = kept;
        step *= 2;
    };
    while overfull - fit > 1 {
        let mid = fit + (overfull - fit) / 2;
        if fits_at(mid) {
            fit = mid;
        } else {
            overfull = mid;
        }
    }
    candidate(fit)
}
