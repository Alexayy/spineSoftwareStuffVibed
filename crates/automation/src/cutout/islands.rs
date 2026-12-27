//! Count connected source regions before underpainting can hide a bad cut.
//! A detached part is evidence to inspect, not a reason to throw pixels away.
use super::{Bounds, Mask, Queued, Source, neighbors};
use serde_json::{Value, json};
use std::collections::VecDeque;

pub(super) fn audit(mask: &mut [Mask], bounds: Bounds, name: &str, threshold: u8) -> Option<Value> {
    let mut queue = VecDeque::new();
    let mut top = Vec::with_capacity(6);
    let (mut components, mut pixels) = (0, 0);
    for start in 0..mask.len() {
        if mask[start] != Source {
            continue;
        }
        mask[start] = Queued;
        queue.push_back(start);
        let (mut x0, mut y0, mut x1, mut y1) = (bounds.w, bounds.h, 0, 0);
        let mut area = 0usize;
        while let Some(i) = queue.pop_front() {
            let (x, y) = (i % bounds.w, i / bounds.w);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            area += 1;
            for (j, _, _) in neighbors(i, bounds) {
                if mask[j] == Source {
                    mask[j] = Queued;
                    queue.push_back(j);
                }
            }
        }
        components += 1;
        pixels += area;
        let rank = top.partition_point(|&(n, _)| n >= area);
        if rank < 5 {
            top.insert(
                rank,
                (
                    area,
                    [bounds.x + x0, bounds.y + y0, x1 - x0 + 1, y1 - y0 + 1],
                ),
            );
            top.truncate(5);
        }
    }
    for p in mask {
        if *p == Queued {
            *p = Source;
        }
    }
    if components < 2 {
        return None;
    }
    let islands = top[1..]
        .iter()
        .map(|(count, rect)| json!({"count":count,"rect":rect}))
        .collect::<Vec<_>>();
    Some(
        json!({"name":name,"alpha_min":threshold,"components":components,"secondary_pixels":pixels-top[0].0,"largest_secondary":islands}),
    )
}
