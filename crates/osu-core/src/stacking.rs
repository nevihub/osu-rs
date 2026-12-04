//! Stacking of objects that sit on top of each other.
//!
//! lazer: osu.Game.Rulesets.Osu/Beatmaps/OsuBeatmapProcessor.cs (`ApplyStacking`, `applyStacking`,
//! `applyStackingOld`, `calculateStackThreshold`).

use crate::beatmap::{HitObject, HitObjectKind};
use crate::vec2::Vec2;

/// The maximum distance between the end of one object and the start of another which allows the
/// objects to be stacked on top of another. lazer: OsuBeatmapProcessor.STACK_DISTANCE.
pub const STACK_DISTANCE: f32 = 3.0;

/// lazer: OsuBeatmapProcessor.ApplyStacking. Version 6 and later use the modern algorithm.
pub(crate) fn apply_stacking(objects: &mut [HitObject], format_version: i32, stack_leniency: f32) {
    if objects.is_empty() {
        return;
    }

    // Reset stacking.
    for h in objects.iter_mut() {
        h.stack_height = 0;
    }

    if format_version >= 6 {
        apply_stacking_new(objects, stack_leniency);
    } else {
        apply_stacking_old(objects, stack_leniency);
    }
}

/// Truncation of `TimePreempt` to int, and keeping the result as float, are both done for stable
/// compatibility. lazer: calculateStackThreshold.
fn calculate_stack_threshold(stack_leniency: f32, h: &HitObject) -> f32 {
    (h.time_preempt as i32) as f32 * stack_leniency
}

fn is_slider(h: &HitObject) -> bool {
    matches!(h.kind, HitObjectKind::Slider(_))
}

fn is_circle(h: &HitObject) -> bool {
    matches!(h.kind, HitObjectKind::Circle)
}

/// lazer: applyStacking(beatmap, hitObjects, 0, Count - 1). With the full range the "extend the end
/// index" pass of lazer never runs, so only the reverse pass is ported.
fn apply_stacking_new(objects: &mut [HitObject], stack_leniency: f32) {
    let start_index = 0usize;
    let extended_end_index = objects.len() - 1;
    let mut extended_start_index = start_index;

    // Reverse pass for stack calculation.
    let mut i = extended_end_index;
    while i > start_index {
        let mut n = i;
        // The object whose stack height is being extended; lazer reassigns `objectI` inside the loops.
        let mut cur = i;

        // We should check every note which has not yet got a stack. Consider two interwound stacks:
        //   o <-1      o <-2
        //    o <-3      o <-4
        // We first process starting from 4 and handle 2, then come backwards until 3 and handle 1.
        // 2 and 1 are ignored in the i loop because they already have a stack value.
        if objects[i].stack_height != 0 || objects[i].is_spinner() {
            i -= 1;
            continue;
        }

        let stack_threshold = calculate_stack_threshold(stack_leniency, &objects[i]);

        if is_circle(&objects[i]) {
            // A hit circle: either a stack of hit circles only, or hit circles underneath a slider.
            // Any other case is handled by the slider branch below.
            while n > 0 {
                n -= 1;

                if objects[n].is_spinner() {
                    continue;
                }

                let end_time = objects[n].end_time;

                // Truncation to integer is required to match stable: both quantities there are integers.
                if ((objects[cur].start_time as i32) - (end_time as i32)) as f32 > stack_threshold {
                    // We are no longer within stacking range of the previous object.
                    break;
                }

                // HitObjects before the specified update range haven't been reset yet.
                if n < extended_start_index {
                    objects[n].stack_height = 0;
                    extended_start_index = n;
                }

                // Special case where circles are moved DOWN and RIGHT (negative stacking) if they are under the
                // *last* slider in a stacked pattern:
                //    o==o <- slider is at original location
                //        o <- hitCircle has stack of -1
                //         o <- hitCircle has stack of -2
                if is_slider(&objects[n]) && Vec2::distance(objects[n].end_position(), objects[cur].position) < STACK_DISTANCE {
                    let offset = objects[cur].stack_height - objects[n].stack_height + 1;
                    let n_end = objects[n].end_position();

                    for o in &mut objects[(n + 1)..=i] {
                        // Each object declared under this slider is offset to appear *below* the slider end.
                        if Vec2::distance(n_end, o.position) < STACK_DISTANCE {
                            o.stack_height -= offset;
                        }
                    }

                    // We have hit a slider. Restart calculation using this as the new base: breaking here keeps the
                    // slider's stack count at 0, so the outer loop handles it.
                    break;
                }

                if Vec2::distance(objects[n].position, objects[cur].position) < STACK_DISTANCE {
                    // Keep processing as if there are no sliders; if we come across a slider this gets cancelled.
                    // Sliders with start positions stacking are a special case also handled here.
                    objects[n].stack_height = objects[cur].stack_height + 1;
                    cur = n;
                }
            }
        } else if is_slider(&objects[i]) {
            // The first slider in a possible stack. From this point on, we ALWAYS stack positive regardless.
            while n > start_index {
                n -= 1;

                if objects[n].is_spinner() {
                    continue;
                }

                if objects[cur].start_time - objects[n].start_time > stack_threshold as f64 {
                    // We are no longer within stacking range of the previous object.
                    break;
                }

                if Vec2::distance(objects[n].end_position(), objects[cur].position) < STACK_DISTANCE {
                    objects[n].stack_height = objects[cur].stack_height + 1;
                    cur = n;
                }
            }
        }

        i -= 1;
    }
}

/// lazer: applyStackingOld (format versions before 6).
fn apply_stacking_old(objects: &mut [HitObject], stack_leniency: f32) {
    for i in 0..objects.len() {
        if objects[i].stack_height != 0 && !is_slider(&objects[i]) {
            continue;
        }

        let mut start_time = objects[i].end_time;
        let mut slider_stack = 0;

        for j in (i + 1)..objects.len() {
            let stack_threshold = calculate_stack_threshold(stack_leniency, &objects[i]);

            if objects[j].start_time - stack_threshold as f64 > start_time {
                break;
            }

            // The start position of the hit object, or the position at the end of the path if it is a slider.
            let position2 = match &objects[i].kind {
                HitObjectKind::Slider(s) => objects[i].position + s.path.position_at(1.0),
                _ => objects[i].position,
            };

            // Note the use of StartTime below doesn't match stable's use of EndTime: in stable, UpdateCalculations
            // is not called on the inner-loop hit object (j), so it has the default EndTime = StartTime.
            if Vec2::distance(objects[j].position, objects[i].position) < STACK_DISTANCE {
                objects[i].stack_height += 1;
                start_time = objects[j].start_time;
            } else if Vec2::distance(objects[j].position, position2) < STACK_DISTANCE {
                // Case for sliders: bump notes down and right, rather than up and left.
                slider_stack += 1;
                objects[j].stack_height -= slider_stack;
                start_time = objects[j].start_time;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beatmap::load_playable;
    use crate::mods::Mods;

    fn map(version: i32, objects: &str) -> String {
        format!(
            "osu file format v{version}\n\n[General]\nStackLeniency: 0.7\n\n[Difficulty]\nCircleSize:5\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n{objects}"
        )
    }

    fn heights(m: &str) -> Vec<i32> {
        load_playable(m.as_bytes(), &Mods::none()).unwrap().objects.iter().map(|o| o.stack_height).collect()
    }

    #[test]
    fn three_circles_on_one_spot_stack_from_the_back() {
        // AR 5: preempt 1200, threshold 840 ms. The last object has height 0, earlier ones go up.
        let m = map(14, "100,100,1000,1,0\n100,100,1100,1,0\n100,100,1200,1,0\n");
        assert_eq!(heights(&m), vec![2, 1, 0]);
    }

    #[test]
    fn far_apart_circles_do_not_stack() {
        let m = map(14, "100,100,1000,1,0\n100,100,3000,1,0\n");
        assert_eq!(heights(&m), vec![0, 0]);
    }

    #[test]
    fn distant_positions_do_not_stack() {
        let m = map(14, "100,100,1000,1,0\n110,100,1100,1,0\n");
        assert_eq!(heights(&m), vec![0, 0]);
    }

    #[test]
    fn circles_under_a_slider_end_go_negative() {
        // The slider ends at (200,100). Walking back from the last circle: circle 2 lifts circle 1 to +1, then the
        // slider rule runs with offset = 1 - 0 + 1 = 2 and drops both circles by it: -1 and -2 (lazer: "o==o, o, o").
        let m = map(14, "100,100,1000,2,0,L|200:100,1,100
200,100,2100,1,0
200,100,2200,1,0
");
        assert_eq!(heights(&m), vec![0, -1, -2]);
    }

    #[test]
    fn slider_head_stacks_under_a_circle_on_it() {
        // A circle starting where an earlier slider started: the slider is stacked upwards.
        let m = map(14, "100,100,1000,2,0,L|200:100,1,100\n100,100,2100,1,0\n");
        assert_eq!(heights(&m), vec![1, 0]);
    }

    #[test]
    fn old_format_uses_the_old_algorithm() {
        // Version 5: the first circle counts the objects stacked on it.
        let m = map(5, "100,100,1000,1,0\n100,100,1100,1,0\n100,100,1200,1,0\n");
        assert_eq!(heights(&m), vec![2, 1, 0]);
    }

    #[test]
    fn spinners_are_skipped() {
        let m = map(14, "100,100,1000,1,0\n256,192,1050,8,0,1100\n100,100,1150,1,0\n");
        let h = heights(&m);
        assert_eq!(h, vec![1, 0, 0]);
    }

    #[test]
    fn stack_offset_uses_scale() {
        let b = load_playable(map(14, "100,100,1000,1,0\n100,100,1100,1,0\n").as_bytes(), &Mods::none()).unwrap();
        let o = &b.objects[0];
        assert_eq!(o.stack_height, 1);
        let expected = 1.0f32 * o.scale * -6.4;
        assert_eq!(o.stacked_position(), Vec2::new(100.0 + expected, 100.0 + expected));
    }
}
