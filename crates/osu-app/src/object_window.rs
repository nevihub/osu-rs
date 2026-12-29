//! Select objects by start time for each play and sound update.
use osu_core::PlayableBeatmap;
use std::ops::Range;

pub(crate) struct ObjectWindow {
    ids: Vec<u32>,
    last: Option<Range<usize>>,
}

impl ObjectWindow {
    pub(crate) fn new(map: &PlayableBeatmap, ids: Vec<u32>) -> Self {
        let ordered = ids.iter().map(|&i| map.objects[i as usize].start_time).is_sorted();
        Self { ids, last: ordered.then_some(0..0) }
    }

    pub(crate) fn ids(&self) -> &[u32] {
        &self.ids
    }

    /// Inclusive bounds. At high refresh rates the previous endpoints usually
    /// still straddle the requested times. Check both neighbours so a seek in
    /// either direction takes the same path as any other change in the range.
    pub(crate) fn range(&mut self, map: &PlayableBeatmap, from: f64, through: f64) -> Range<usize> {
        let ids = &self.ids;
        let start = |&i: &u32| map.objects[i as usize].start_time;
        let before = |i: &u32| start(i) < from;
        let in_time = |i: &u32| start(i) <= through;
        if let Some(last) = &mut self.last {
            last.start = boundary(ids, last.start, before);
            last.end = boundary(ids, last.end, in_time);
            last.start..last.end.max(last.start)
        } else {
            // Preserve the uncached search on a map supplied out of order.
            let lo = ids.partition_point(before);
            lo..ids.partition_point(in_time).max(lo)
        }
    }
}

fn boundary(ids: &[u32], at: usize, pred: impl Fn(&u32) -> bool) -> usize {
    if (at == 0 || pred(&ids[at - 1])) && (at == ids.len() || !pred(&ids[at])) {
        at
    } else {
        ids.partition_point(pred)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_boundaries_match_full_search_after_ties_jumps_and_rewinds() {
        let map = osu_core::load_playable(
            b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nOverallDifficulty:5\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n\
              80,100,1000,1,0\n90,100,1500,1,0\n100,100,1500,1,0\n120,100,2000,1,0\n",
            &osu_core::Mods::none(),
        ).unwrap();
        let mut ties = ObjectWindow::new(&map, vec![0, 1, 2, 3]);
        assert_eq!(ties.range(&map, 1500.0, 1500.0), 1..3);
        let times = [-1.0, 1000.0, 1499.99, 1500.0, 1500.01, 2000.0, 3000.0];
        for ids in [vec![], vec![0], vec![0, 1, 2, 3], vec![1, 3], vec![3, 0, 1, 2]] {
            let mut window = ObjectWindow::new(&map, ids.clone());
            for from in times.into_iter().chain(times.into_iter().rev()) {
                for through in times.into_iter().rev().chain(times) {
                    let lo = ids.partition_point(|&i| map.objects[i as usize].start_time < from);
                    let hi = ids.partition_point(|&i| map.objects[i as usize].start_time <= through);
                    let expected = lo..hi.max(lo);
                    assert_eq!(window.range(&map, from, through), expected);
                    assert_eq!(window.range(&map, from, through), expected);
                }
            }
        }
    }
}
