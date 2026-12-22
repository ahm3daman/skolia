use super::*;

/// `text` as boxes 6 wide and `height` tall from `(left, bottom)`, stored level.
fn sized(text: &str, left: f32, bottom: f32, height: f32) -> Vec<StoredChar> {
    text.chars()
        .enumerate()
        .map(|(i, ch)| {
            let x = left + i as f32 * 6.0;
            let rect = Some((x, bottom, x + 6.0, bottom + height));
            (TextChar { ch, rect }, true)
        })
        .collect()
}

fn run(text: &str, left: f32, bottom: f32) -> Vec<StoredChar> {
    sized(text, left, bottom, 12.0)
}

/// A slanted line climbing across the page, as a watermark does.
fn watermark() -> Vec<StoredChar> {
    "abcde"
        .chars()
        .enumerate()
        .map(|(i, ch)| {
            let (x, y) = (i as f32 * 40.0, 40.0 + i as f32 * 10.0);
            let rect = Some((x, y, x + 6.0, y + 12.0));
            (TextChar { ch, rect }, false)
        })
        .collect()
}

fn read(runs: &[Vec<StoredChar>]) -> String {
    reading_order(runs.concat()).iter().map(|c| c.ch).collect()
}

/// What `read` gives for a page that is left as stored.
fn as_stored(runs: &[Vec<StoredChar>]) -> String {
    runs.concat().iter().map(|(c, _)| c.ch).collect()
}

#[test]
fn formulas_stored_after_the_words_go_back_to_their_places() {
    let stored = [
        // The words of three lines, with holes where the formulas are.
        run("so ", 0.0, 100.0),
        run(" holds", 36.0, 100.0),
        run(" is small", 12.0, 80.0),
        run("The end.", 0.0, 20.0),
        // Then the formulas: inline, at the start of a line, and on a line of its own
        // with its number far off to the right.
        run("Q = 0", 18.0, 100.0),
        run("ab", 0.0, 80.0),
        run("E = mc", 24.0, 50.0),
        run("(10)", 200.0, 50.0),
    ];
    assert_eq!(
        read(&stored),
        "so Q = 0 holds\nab is small\nE = mc (10)\nThe end."
    );
}

#[test]
fn a_centred_formula_goes_above_a_line_that_starts_with_a_short_word() {
    let stored = [
        run("We ", 0.0, 20.0),
        run(" write it all out here", 48.0, 20.0),
        // The formula above shares no columns with the short word.
        run("E = mc", 90.0, 60.0),
        run("Q", 18.0, 20.0),
    ];
    assert_eq!(read(&stored), "E = mc\nWe Q write it all out here");
}

#[test]
fn a_formula_over_the_right_column_stays_in_it() {
    let stored = [
        run("left column line", 0.0, 60.0),
        run("right column line", 110.0, 60.0),
        run("E = mc", 130.0, 100.0),
    ];
    assert_eq!(read(&stored), "left column line\nE = mc\nright column line");
}

#[test]
fn a_page_stored_in_order_is_left_exactly_as_it_was() {
    // Two columns, the left one whole before the right, with Pdfium's own line break.
    let break_line = TextChar {
        ch: '\n',
        rect: None,
    };
    let stored = [
        run("left one", 0.0, 100.0),
        vec![(break_line, true)],
        run("left two", 0.0, 20.0),
        run("right one", 55.0, 100.0),
        run("right two", 55.0, 20.0),
    ];
    assert_eq!(read(&stored), as_stored(&stored));
}

#[test]
fn a_label_or_heading_across_a_gutter_does_not_set_off_reordering() {
    for beside in [
        [run("(1)", 88.0, 60.0), run("item", 114.0, 60.0)].concat(),
        sized("4 Results", 88.0, 60.0, 24.0),
    ] {
        let stored = [
            run("one left line", 0.0, 100.0),
            run("two left line", 0.0, 80.0),
            run("six left line", 0.0, 60.0),
            run("right", 88.0, 100.0),
            beside,
        ];
        assert_eq!(read(&stored), as_stored(&stored));
    }
}

#[test]
fn moving_a_formula_keeps_two_columns_apart() {
    let stored = [
        run("one left line", 0.0, 100.0),
        run("two left line", 0.0, 60.0),
        run("end left line", 0.0, 20.0),
        // The right column starts 10 points past the left one, with a list label and a
        // heading on the left column's baselines.
        run("right", 88.0, 100.0),
        run("(1)", 88.0, 60.0),
        run("item", 114.0, 60.0),
        sized("4 Results", 88.0, 20.0, 24.0),
        run("mid left line", 0.0, 80.0),
    ];
    assert_eq!(
        read(&stored),
        "one left line\nmid left line\ntwo left line\nend left line\nright\n(1) item\n4 Results"
    );
}

#[test]
fn a_watermark_does_not_set_off_reordering() {
    let stored = [
        watermark(),
        run("one left line", 0.0, 100.0),
        run("two left line", 0.0, 20.0),
        run("right one", 88.0, 100.0),
        run("right two", 88.0, 20.0),
    ];
    assert_eq!(read(&stored), as_stored(&stored));
}

#[test]
fn slanted_text_is_not_moved_or_moved_around() {
    let stored = [
        watermark(),
        run("go ", 0.0, 100.0),
        run("the end", 0.0, 20.0),
        run("on", 18.0, 100.0),
    ];
    assert_eq!(read(&stored), "abcde\ngo on\nthe end");
}
