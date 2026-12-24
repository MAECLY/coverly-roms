//! Copies that may be discs of one game ([`super::alike`]) stay in one
//! folder. When only the dates chose the copy of one, the one beside the
//! others stays instead; when a save or another rule wants each in a place of
//! its own, all of them are left alone. The played copy is never the one that
//! gives way.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use super::{alike, DupGroup, GroupAction, KeepReason};

/// Which groups of a plan may be discs of one game, by their position. It
/// depends on where the copies are, not on which one stays.
pub(super) struct Ties {
    beside: BTreeMap<usize, BTreeSet<usize>>,
    /// The folders with copies of one group only.
    alone: HashSet<PathBuf>,
}

impl Ties {
    pub fn of(groups: &[DupGroup]) -> Ties {
        let (mut copies, mut held) = (Vec::new(), HashMap::<&Path, BTreeSet<usize>>::new());
        for (n, g) in groups.iter().enumerate() {
            for m in &g.members {
                copies.push(alike::Copy {
                    system: &g.system,
                    group: n,
                    unit: &m.unit,
                    keeper: None,
                });
                held.entry(folder(&m.unit.primary)).or_default().insert(n);
            }
        }
        let mut beside: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for (a, b) in alike::pairs(&copies) {
            let (a, b) = (copies[a].group, copies[b].group);
            beside.entry(a).or_default().insert(b);
            beside.entry(b).or_default().insert(a);
        }
        let one = held.into_iter().filter(|(_, of)| of.len() == 1);
        Ties {
            beside,
            alone: one.map(|(dir, _)| dir.to_path_buf()).collect(),
        }
    }

    /// Two discs there are together: in one folder, or each in its own beside
    /// the other.
    fn together(&self, a: &Path, b: &Path) -> bool {
        let (a, b) = (folder(a), folder(b));
        let own = |dir: &Path| self.alone.contains(dir);
        a == b || (a.parent() == b.parent() && own(a) && own(b))
    }
}

fn folder(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
}

fn stays(g: &DupGroup) -> &Path {
    &g.members[g.keeper].unit.primary
}

/// Makes the copies that stay of each game be in one folder, and says which
/// groups can't. `known` are the groups with a set of the plan, which has its
/// own rule. `with` is a group with that member as the copy that stays, if it
/// may be.
pub(super) fn keep_in_one_place(
    groups: &mut [DupGroup],
    ties: &Ties,
    known: &dyn Fn(&DupGroup) -> bool,
    with: &dyn Fn(usize, usize) -> Option<DupGroup>,
) -> BTreeSet<usize> {
    let acts: BTreeSet<usize> = (ties.beside.keys().copied())
        .filter(|n| groups[*n].action == GroupAction::Act)
        .collect();
    let set: BTreeSet<usize> = (acts.iter().copied())
        .filter(|n| known(&groups[*n]))
        .collect();
    let mut beside: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &n in &acts {
        let others = ties.beside[&n].intersection(&acts).copied();
        // Two sets that the plan knows are not one.
        let one = others.filter(|other| !(set.contains(&n) && set.contains(other)));
        beside.insert(n, one.collect());
    }
    // From the ones that a rule chose to the ones beside them.
    let mut todo: VecDeque<usize> = (acts.iter().copied())
        .filter(|n| groups[*n].reason != KeepReason::Tie || set.contains(n))
        .collect();
    let mut settled: BTreeSet<usize> = todo.iter().copied().collect();
    let mut rest = acts.iter().copied();
    loop {
        let n = match todo.pop_front() {
            Some(n) => n,
            None => {
                let Some(n) = rest.find(|n| !settled.contains(n)) else {
                    break;
                };
                settle(groups, ties, n, &beside[&n], &settled, with);
                settled.insert(n);
                n
            }
        };
        for &other in &beside[&n] {
            if !settled.contains(&other) {
                settle(groups, ties, other, &beside[&other], &settled, with);
                settled.insert(other);
                todo.push_back(other);
            }
        }
    }
    let mut apart = BTreeSet::new();
    for (&a, others) in &beside {
        for &b in others.iter().filter(|b| **b > a) {
            if !ties.together(stays(&groups[a]), stays(&groups[b])) {
                // The third disc of the two stays too.
                let third = others.iter().filter(|n| beside[&b].contains(n));
                apart.extend(third.copied().chain([a, b]));
            }
        }
    }
    apart
}

/// Chooses the copy of the group `n` that is with most of the ones `beside`
/// it: first the ones that are `settled`. The one it has wins a tie.
fn settle(
    groups: &mut [DupGroup],
    ties: &Ties,
    n: usize,
    beside: &[usize],
    settled: &BTreeSet<usize>,
    with: &dyn Fn(usize, usize) -> Option<DupGroup>,
) {
    let g = &groups[n];
    let score = |m: usize| {
        let at = &g.members[m].unit.primary;
        let (done, open): (Vec<usize>, Vec<usize>) =
            beside.iter().partition(|n| settled.contains(n));
        let near = done
            .iter()
            .filter(|n| ties.together(at, stays(&groups[**n])));
        let could = open.iter().filter(|n| {
            let mut all = groups[**n].members.iter();
            all.any(|m| ties.together(at, &m.unit.primary))
        });
        (near.count(), could.count(), m == g.keeper)
    };
    let mut order: Vec<_> = (0..g.members.len()).map(|m| (score(m), m)).collect();
    order.sort_by(|(a, x), (b, y)| b.cmp(a).then(x.cmp(y)));
    for (_, m) in order {
        if m == g.keeper {
            return;
        }
        if let Some(moved) = with(n, m) {
            groups[n] = moved;
            return;
        }
    }
}
