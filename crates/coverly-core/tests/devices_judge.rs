//! Which card is this, on paper (devices spec V7, the table).

use coverly_core::devices::identity::{judge, CardClue, IdClue, Score, Verdict};
use coverly_core::devices::AskWhy;

fn ids<const N: usize>(all: [&str; N]) -> Vec<String> {
    all.map(String::from).to_vec()
}

#[test]
fn verdicts() {
    let s = |storage: &str, id, found, sample| Score {
        storage_id: storage.into(),
        id,
        shared: false,
        other_disk: false,
        found,
        sample,
        card: CardClue::Unknown,
        card_shared: false,
        odd: None,
    };
    use {AskWhy::*, IdClue::*, Verdict::*};
    // its id and its content; no id, content alone
    assert_eq!(judge("a", &[s("a", Same, 60, 64)]), Sure);
    assert_eq!(
        judge("a", &[s("a", Unknown, 52, 64), s("b", Unknown, 10, 64)]),
        Sure
    );
    // two alike, and a small lead
    assert_eq!(
        judge("a", &[s("a", Unknown, 64, 64), s("b", Unknown, 64, 64)]),
        Ask(Alike, ids(["a", "b"]))
    );
    assert_eq!(
        judge("a", &[s("a", Unknown, 52, 64), s("b", Unknown, 45, 64)]),
        Ask(Alike, ids(["a", "b"]))
    );
    // two cards with the same games, both stored: a rival whose own id is another is no rival
    assert_eq!(
        judge("a", &[s("a", Same, 64, 64), s("b", Other, 64, 64)]),
        Sure
    );
    assert_eq!(
        judge("b", &[s("a", Same, 64, 64), s("b", Other, 64, 64)]),
        No
    );
    // the same, with only one stored: another card, or this one formatted
    assert_eq!(
        judge("a", &[s("a", Other, 64, 64)]),
        Ask(OtherCard, ids(["a"]))
    );
    assert_eq!(judge("a", &[s("a", Other, 20, 64)]), No);
    // the id says yes and the content little; the id says one and the content another
    assert_eq!(
        judge("a", &[s("a", Same, 20, 64)]),
        Ask(
            ChangedALot {
                found: 20,
                sample: 64
            },
            ids(["a"])
        )
    );
    assert_eq!(
        judge("a", &[s("a", Same, 2, 64), s("b", Unknown, 64, 64)]),
        Ask(IdAndContentDisagree, ids(["a", "b"]))
    );
    assert_eq!(
        judge("a", &[s("a", Same, 2, 64), s("b", Other, 64, 64)]),
        Ask(IdAndContentDisagree, ids(["a", "b"]))
    );
    // a cloned id asks even alone
    assert_eq!(
        judge(
            "a",
            &[Score {
                shared: true,
                ..s("a", Same, 64, 64)
            }]
        ),
        Ask(SharedId, ids(["a"]))
    );
    // too few files, and none
    assert_eq!(
        judge("a", &[s("a", Same, 2, 2)]),
        Ask(
            ChangedALot {
                found: 2,
                sample: 2
            },
            ids(["a"])
        )
    );
    assert_eq!(judge("a", &[s("a", Same, 0, 0)]), Ask(Empty, ids(["a"])));
    // another size of disk is another disk; somebody else's card; nothing in common
    assert_eq!(
        judge(
            "a",
            &[Score {
                other_disk: true,
                ..s("a", Unknown, 64, 64)
            }]
        ),
        No
    );
    assert_eq!(
        judge("a", &[s("a", Unknown, 1, 64), s("b", Unknown, 64, 64)]),
        No
    );
    assert_eq!(judge("a", &[s("a", Unknown, 0, 64)]), No);
}

#[test]
fn what_the_table_leaves_between_its_rows() {
    let s = |storage: &str, id, found, sample| Score {
        storage_id: storage.into(),
        id,
        shared: false,
        other_disk: false,
        found,
        sample,
        card: CardClue::Unknown,
        card_shared: false,
        odd: None,
    };
    use {AskWhy::*, IdClue::*, Verdict::*};
    // The content of one on the card of the other: it asks for both.
    let crossed = [s("a", Same, 2, 64), s("b", Unknown, 64, 64)];
    assert_eq!(
        judge("b", &crossed),
        Ask(IdAndContentDisagree, ids(["a", "b"]))
    );
    // Two stored ones without games, and an empty card of no known id.
    let empties = [s("a", Unknown, 0, 0), s("b", Unknown, 0, 0)];
    assert_eq!(judge("a", &empties), Ask(Empty, ids(["a", "b"])));
    // An empty one is not taken for a card that is of somebody.
    let full = [s("a", Unknown, 0, 0), s("b", Unknown, 64, 64)];
    assert_eq!(judge("a", &full), No);
    // Two games are too few to be sure, and enough to ask.
    assert_eq!(
        judge("a", &[s("a", Unknown, 2, 2)]),
        Ask(
            ChangedALot {
                found: 2,
                sample: 2
            },
            ids(["a"])
        )
    );
    // Two clones that were added: both, whichever is asked for.
    let clones = [
        Score {
            shared: true,
            ..s("a", Same, 64, 64)
        },
        Score {
            shared: true,
            ..s("b", Same, 64, 64)
        },
    ];
    for target in ["a", "b"] {
        assert_eq!(judge(target, &clones), Ask(SharedId, ids(["a", "b"])));
    }
    assert_eq!(judge("nobody", &clones), No);
    // Its id on a disk of another size may be a copy on a bigger card.
    let bigger = Score {
        other_disk: true,
        ..s("a", Same, 64, 64)
    };
    assert_eq!(judge("a", &[bigger]), Ask(OtherCard, ids(["a"])));
}

/// Over every combination of clues, one folder is never two cards at once.
#[test]
fn a_question_wins_over_a_yes() {
    let mut all = Vec::new();
    for id in [IdClue::Same, IdClue::Other, IdClue::Unknown] {
        for shared in [false, true] {
            for other_disk in [false, true] {
                for found in [0, 2, 45, 52, 64] {
                    all.push((id, shared, other_disk, found));
                }
            }
        }
    }
    let score = |name: &str, (id, shared, other_disk, found)| Score {
        storage_id: name.into(),
        id,
        shared,
        other_disk,
        found,
        sample: 64,
        card: CardClue::Unknown,
        card_shared: false,
        odd: None,
    };
    let mut sure = 0;
    for a in &all {
        for b in &all {
            let scores = [score("a", *a), score("b", *b)];
            if judge("a", &scores) == Verdict::Sure {
                sure += 1;
                assert_ne!(judge("b", &scores), Verdict::Sure, "{scores:?}");
            }
        }
    }
    assert!(sure > 0);
}

/// The clues of the card's own file (V45), row by row.
#[test]
fn verdicts_with_a_card_file() {
    let s = |storage: &str, id, found, card| Score {
        storage_id: storage.into(),
        id,
        shared: false,
        other_disk: false,
        found,
        sample: 64,
        card,
        card_shared: false,
        odd: None,
    };
    use {AskWhy::*, CardClue as C, IdClue::*, Verdict::*};
    let bigger = |s| Score {
        other_disk: true,
        ..s
    };
    // 1: another disk, and nothing else says it is this one
    assert_eq!(judge("a", &[bigger(s("a", Other, 64, C::Other))]), No);
    assert_eq!(judge("a", &[bigger(s("a", Unknown, 64, C::Unknown))]), No);
    // 2: its file on another volume, or on one of another size
    assert_eq!(
        judge("a", &[s("a", Other, 64, C::Same)]),
        Ask(MaybeCopy, ids(["a"]))
    );
    assert_eq!(
        judge("a", &[bigger(s("a", Same, 64, C::Same))]),
        Ask(MaybeCopy, ids(["a"]))
    );
    // 3: its place or its index are not what they should be
    for odd in [MaybeCopy, OlderCopy, OtherBranch] {
        let a = Score {
            odd: Some(odd),
            ..s("a", Same, 64, C::Same)
        };
        assert_eq!(judge("a", &[a]), Ask(odd, ids(["a"])));
    }
    // 4: seen in two cards
    let shared = |storage| Score {
        card_shared: true,
        ..s(storage, Same, 64, C::Same)
    };
    assert_eq!(
        judge(
            "a",
            &[shared("a"), shared("b"), s("c", Other, 64, C::Other)]
        ),
        Ask(SharedId, ids(["a", "b"]))
    );
    // 5: it is the file of another one
    let b = s("b", Unknown, 64, C::Same);
    assert_eq!(judge("a", &[s("a", Unknown, 64, C::Other), b.clone()]), No);
    assert_eq!(
        judge("a", &[s("a", Same, 64, C::Other), b.clone()]),
        Ask(IdAndContentDisagree, ids(["a", "b"]))
    );
    let two = Score {
        shared: true,
        ..s("a", Same, 64, C::Other)
    };
    assert_eq!(judge("a", &[two, b.clone()]), No);
    // 6: a file that nobody here has
    assert_eq!(
        judge("a", &[s("a", Same, 64, C::Other)]),
        Ask(OtherCard, ids(["a"]))
    );
    assert_eq!(
        judge("a", &[s("a", Unknown, 64, C::Other)]),
        Ask(OtherCard, ids(["a"]))
    );
    assert_eq!(judge("a", &[s("a", Unknown, 20, C::Other)]), No);
    // 7: the id of the volume is in two cards, and the file tells them apart
    let two = |card| Score {
        shared: true,
        ..s("a", Same, 64, card)
    };
    assert_eq!(judge("a", &[two(C::Unknown)]), Ask(SharedId, ids(["a"])));
    assert_eq!(judge("a", &[two(C::Same)]), Sure);
    // 8: the volume says one, and the file another
    assert_eq!(
        judge("a", &[s("a", Same, 64, C::Unknown), b.clone()]),
        Ask(IdAndContentDisagree, ids(["a", "b"]))
    );
    // 9: both, whoever else has the same games
    assert_eq!(
        judge(
            "a",
            &[s("a", Same, 64, C::Same), s("b", Unknown, 64, C::Unknown)]
        ),
        Sure
    );
    let empty = Score {
        sample: 0,
        ..s("a", Same, 0, C::Same)
    };
    assert_eq!(judge("a", &[empty]), Sure);
    // 10: the file alone settles nothing
    let little = s("a", Unknown, 2, C::Same);
    assert_eq!(
        judge("a", &[little.clone(), s("b", Unknown, 64, C::Unknown)]),
        Ask(IdAndContentDisagree, ids(["a", "b"]))
    );
    assert_eq!(
        judge(
            "a",
            &[Score {
                found: 0,
                sample: 0,
                ..little.clone()
            }]
        ),
        Ask(Empty, ids(["a"]))
    );
    assert_eq!(
        judge("a", &[little]),
        Ask(
            ChangedALot {
                found: 2,
                sample: 64
            },
            ids(["a"])
        )
    );
    // without an id, its file and its games are enough, unless another has them
    assert_eq!(judge("a", &[s("a", Unknown, 64, C::Same)]), Sure);
    assert_eq!(
        judge(
            "a",
            &[
                s("a", Unknown, 64, C::Same),
                s("b", Unknown, 64, C::Unknown)
            ]
        ),
        Ask(Alike, ids(["a", "b"]))
    );
}
