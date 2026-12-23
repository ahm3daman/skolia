use super::*;

fn mark(kind: MarkKind, ours: bool) -> Mark {
    Mark {
        index: 0,
        kind,
        rects: vec![(10.0, 20.0, 30.0, 40.0)],
        text: "said".into(),
        ours,
    }
}

fn editor(kind: MarkKind, target: Target) -> Editor {
    Editor::new(0, kind, (200.0, 260.0), target, Pos2::ZERO)
}

#[test]
fn only_typed_text_is_unsaved() {
    let words = annot::highlight(0, &[(10.0, 20.0, 30.0, 30.0)], annot::COMMENT_TINT);
    let target = Target::Selection(words.into_iter().collect());
    let mut new = editor(MarkKind::Highlight, target);
    assert!(!new.unsaved() && new.edit().is_none());
    new.text = " \n".into();
    assert!(!new.unsaved() && new.edit().is_none());
    new.text = "typed".into();
    assert!(new.unsaved());
    assert!(matches!(
        new.edit(),
        Some(Edit::Ready(Change::Add(on))) if on[0].note == "typed"
    ));

    // Emptying a highlight's comment takes it off; an emptied sticky note is not written.
    for (kind, written) in [(MarkKind::Highlight, true), (MarkKind::Comment, false)] {
        let mut old = editor(kind, Target::Existing(mark(kind, true)));
        old.text.clear();
        assert_eq!(old.edit().is_some(), written, "{kind:?}");
    }

    let mut old = editor(
        MarkKind::Comment,
        Target::Existing(mark(MarkKind::Comment, false)),
    );
    assert!(!old.unsaved() && old.edit().is_none());
    old.text.push_str(" more");
    assert!(matches!(
        old.edit(),
        Some(Edit::Ready(Change::EditNote { .. }))
    ));
}

#[test]
fn a_text_box_is_lettered_again_where_it_is_unless_another_reader_made_it() {
    let target = |ours| Target::Existing(mark(MarkKind::TextBox, ours));
    let mut ours = editor(MarkKind::TextBox, target(true));
    ours.text = "new".into();
    assert!(matches!(
        ours.edit(),
        Some(Edit::Letter { at, replacing: Some(_), .. }) if at == (10.0, 40.0)
    ));
    let mut theirs = editor(MarkKind::TextBox, target(false));
    theirs.text = "new".into();
    assert!(theirs.read_only() && theirs.edit().is_none());
}
