use std::cmp::{Ordering, Reverse};
use std::collections::{BinaryHeap, HashMap};

use super::simd::{EMBED_DIM, Row512, dot512, gemv_1x4};

const RELATED_TOP_M: usize = 6;
const EXACT_LIMIT: usize = 20_000;
const EXACT_ROUNDS: usize = 12;
const BATCH_SIZE: usize = 2048;
const BATCH_ROUNDS: usize = 100;
const EMPTY_BATCH_PATIENCE: usize = 10;
const CONVERGENCE_PATIENCE: usize = 5;
const MAX_EDGE_CANDIDATES: usize = 128;
const MIN_EDGE_SIMILARITY: f32 = 0.15;
const ZERO_ROW: Row512 = Row512([0.0; EMBED_DIM]);
const UNASSIGNED: u32 = u32::MAX;

#[derive(Clone, Debug)]
pub struct KMeansResult {
    pub k: usize,
    pub centers: Vec<Row512>,
    pub labels: Vec<u32>,
    pub counts: Vec<u32>,
    pub related: Vec<Vec<u32>>,
    pub related_rev: Vec<Vec<u32>>,
}

pub fn stepped_k(n: usize) -> usize {
    if n == 0 {
        0
    } else if n < 64 {
        1
    } else {
        ((n as f64).sqrt() / 2.0)
            .round()
            .clamp(8.0, 256.0)
            .min(n as f64) as usize
    }
}

/// Ranks the other unit centers by cosine similarity and builds the reverse lists.
pub fn build_related_clusters(centers: &[Row512], top_m: usize) -> (Vec<Vec<u32>>, Vec<Vec<u32>>) {
    let k = centers.len();
    if k <= 1 {
        return (Vec::new(), Vec::new());
    }

    let limit = top_m.min(k - 1);
    let mut related = vec![Vec::new(); k];
    let mut related_rev = vec![Vec::new(); k];
    if limit == 0 {
        return (related, related_rev);
    }

    let mut scores = vec![0.0; k];
    let mut neighbors = Vec::with_capacity(k - 1);
    for (a, center) in centers.iter().enumerate() {
        gemv_1x4(center, centers, &mut scores);
        neighbors.clear();
        neighbors.extend((0..k).filter(|&b| b != a));
        neighbors
            .sort_unstable_by(|&b, &c| scores[c].total_cmp(&scores[b]).then_with(|| b.cmp(&c)));
        for &b in &neighbors[..limit] {
            related[a].push(b as u32);
            related_rev[b].push(a as u32);
        }
    }
    (related, related_rev)
}

struct Random(u64);

impl Random {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        })
    }

    fn next(&mut self) -> u64 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.0 = value;
        value
    }

    fn index(&mut self, len: usize) -> usize {
        (self.next() % len as u64) as usize
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

fn initial_centers(vectors: &[Row512], k: usize, random: &mut Random) -> Vec<Row512> {
    let mut centers = Vec::with_capacity(k);
    let mut selected = vec![false; vectors.len()];
    let mut best_sim = vec![f32::NEG_INFINITY; vectors.len()];
    let mut weights = vec![0.0; vectors.len()];
    let mut index = random.index(vectors.len());
    loop {
        let mut center = vectors[index];
        center.l2_normalize_in_place();
        centers.push(center);
        if centers.len() == k {
            return centers;
        }
        selected[index] = true;

        let mut total = 0.0;
        for (i, vector) in vectors.iter().enumerate() {
            weights[i] = if selected[i] {
                0.0
            } else {
                best_sim[i] = best_sim[i].max(dot512(vector, &center));
                let distance = f64::from((1.0 - best_sim[i]).max(0.0));
                distance * distance
            };
            total += weights[i];
        }

        if total > 0.0 && total.is_finite() {
            let mut target = random.unit() * total;
            let mut last = index;
            for (i, &weight) in weights.iter().enumerate().filter(|&(_, &w)| w > 0.0) {
                last = i;
                if target < weight {
                    break;
                }
                target -= weight;
            }
            index = last;
        } else {
            let remaining = vectors.len() - centers.len();
            index = selected
                .iter()
                .enumerate()
                .filter(|&(_, &used)| !used)
                .nth(random.index(remaining))
                .unwrap()
                .0;
        }
    }
}

fn nearest(vector: &Row512, centers: &[Row512], scores: &mut [f32], previous: u32) -> (usize, f32) {
    gemv_1x4(vector, centers, scores);
    // Keep an existing assignment on a tie so duplicate centers can share members.
    let mut best = if (previous as usize) < centers.len() {
        previous as usize
    } else {
        0
    };
    for i in 0..centers.len() {
        if scores[i] > scores[best] {
            best = i;
        }
    }
    (best, scores[best])
}

fn assign_all(
    vectors: &[Row512],
    centers: &[Row512],
    labels: &mut [u32],
    counts: &mut [u32],
    similarities: &mut [f32],
    scores: &mut [f32],
) -> bool {
    let mut changed = false;
    counts.fill(0);
    for ((vector, label), similarity) in vectors.iter().zip(labels).zip(similarities) {
        let (cluster, score) = nearest(vector, centers, scores, *label);
        changed |= *label != cluster as u32;
        *label = cluster as u32;
        *similarity = score;
        counts[cluster] += 1;
    }
    changed
}

fn repair_empty_clusters(labels: &mut [u32], counts: &mut [u32], similarities: &[f32]) {
    if !counts.contains(&0) {
        return;
    }
    let mut candidates: Vec<_> = (0..labels.len()).collect();
    candidates.sort_unstable_by(|&a, &b| {
        similarities[a]
            .total_cmp(&similarities[b])
            .then_with(|| a.cmp(&b))
    });
    let mut candidates = candidates.into_iter();
    for cluster in 0..counts.len() {
        if counts[cluster] != 0 {
            continue;
        }
        // Only split clusters that retain a member after the move.
        let i = candidates
            .find(|&i| counts[labels[i] as usize] > 1)
            .expect("k is bounded by the number of vectors");
        counts[labels[i] as usize] -= 1;
        labels[i] = cluster as u32;
        counts[cluster] = 1;
    }
}

fn fit_exact(vectors: &[Row512], centers: &mut [Row512], labels: &mut [u32], counts: &mut [u32]) {
    let mut scores = vec![0.0; centers.len()];
    let mut similarities = vec![0.0; vectors.len()];
    let mut sums = vec![ZERO_ROW; centers.len()];
    for _ in 0..EXACT_ROUNDS {
        if !assign_all(
            vectors,
            centers,
            labels,
            counts,
            &mut similarities,
            &mut scores,
        ) {
            return;
        }
        repair_empty_clusters(labels, counts, &similarities);

        sums.fill(ZERO_ROW);
        for (vector, &label) in vectors.iter().zip(labels.iter()) {
            for (sum, &value) in sums[label as usize].0.iter_mut().zip(&vector.0) {
                *sum += value;
            }
        }
        for (center, sum) in centers.iter_mut().zip(&mut sums) {
            // A positive scalar divisor has no effect after L2 normalization.
            if sum.l2_normalize_in_place() {
                *center = *sum;
            }
        }
    }
    assign_all(
        vectors,
        centers,
        labels,
        counts,
        &mut similarities,
        &mut scores,
    );
}

fn fit_minibatch(
    vectors: &[Row512],
    centers: &mut [Row512],
    labels: &mut [u32],
    counts: &mut [u32],
    random: &mut Random,
) {
    let k = centers.len();
    let mut indices: Vec<_> = (0..vectors.len()).collect();
    let mut scores = vec![0.0; k];
    let mut seen = vec![0_u64; k];
    let mut sums = vec![ZERO_ROW; k];
    let mut hits = vec![0_u32; k];
    let mut idle_rounds = vec![0; k];
    let mut batch = Vec::with_capacity(BATCH_SIZE);
    let mut quiet_rounds = 0;

    for _ in 0..BATCH_ROUNDS {
        sums.fill(ZERO_ROW);
        hits.fill(0);
        batch.clear();
        // A partial Fisher-Yates shuffle draws a fresh batch without replacement.
        for offset in 0..BATCH_SIZE {
            let draw = offset + random.index(indices.len() - offset);
            indices.swap(offset, draw);
            let index = indices[offset];
            let vector = &vectors[index];
            let (cluster, similarity) = nearest(vector, centers, &mut scores, UNASSIGNED);
            batch.push((index, similarity));
            hits[cluster] += 1;
            for (sum, &value) in sums[cluster].0.iter_mut().zip(&vector.0) {
                *sum += value;
            }
        }

        if (0..k).any(|c| hits[c] == 0 && (seen[c] == 0 || idle_rounds[c] >= EMPTY_BATCH_PATIENCE))
        {
            batch.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        }
        let mut moved = false;
        let mut rebirth = batch.iter();
        for (cluster, center) in centers.iter_mut().enumerate() {
            let mut next = sums[cluster];
            if hits[cluster] > 0 {
                for (value, &old) in next.0.iter_mut().zip(&center.0) {
                    *value += old * seen[cluster] as f32;
                }
                seen[cluster] += u64::from(hits[cluster]);
                idle_rounds[cluster] = 0;
            } else {
                idle_rounds[cluster] += 1;
                if seen[cluster] != 0 && idle_rounds[cluster] <= EMPTY_BATCH_PATIENCE {
                    continue;
                }
                let Some(&(index, _)) = rebirth.next() else {
                    continue;
                };
                next = vectors[index];
                seen[cluster] = 0;
                idle_rounds[cluster] = 0;
            }

            if next.l2_normalize_in_place() {
                let change: f32 = next
                    .0
                    .iter()
                    .zip(&center.0)
                    .map(|(&a, &b)| (a - b).powi(2))
                    .sum();
                moved |= change > 1e-6;
                *center = next;
            }
        }

        quiet_rounds = if moved { 0 } else { quiet_rounds + 1 };
        if quiet_rounds >= CONVERGENCE_PATIENCE {
            break;
        }
    }

    let mut similarities = vec![0.0; vectors.len()];
    assign_all(
        vectors,
        centers,
        labels,
        counts,
        &mut similarities,
        &mut scores,
    );
}

/// Fits spherical K-means to the library's L2-normalized vectors.
pub fn spherical_kmeans_fit(vectors: &[Row512], k: usize, seed: u64) -> KMeansResult {
    let k = k.min(vectors.len());
    let mut random = Random::new(seed);
    let (centers, labels, counts) = if k == 0 {
        (Vec::new(), Vec::new(), Vec::new())
    } else {
        let mut centers = initial_centers(vectors, k, &mut random);
        let mut labels = vec![UNASSIGNED; vectors.len()];
        let mut counts = vec![0; k];
        if vectors.len() <= EXACT_LIMIT {
            fit_exact(vectors, &mut centers, &mut labels, &mut counts);
        } else {
            fit_minibatch(vectors, &mut centers, &mut labels, &mut counts, &mut random);
        }
        (centers, labels, counts)
    };
    let (related, related_rev) = build_related_clusters(&centers, RELATED_TOP_M);
    KMeansResult {
        k,
        centers,
        labels,
        counts,
        related,
        related_rev,
    }
}

/// Updates the nearest center. With no centers, returns 0 without an update.
pub fn online_assign_and_update(vec: &Row512, centers: &mut [Row512], counts: &mut [u32]) -> u32 {
    assert_eq!(centers.len(), counts.len());
    if centers.is_empty() {
        return 0;
    }
    let mut scores = vec![0.0; centers.len()];
    let (best, _) = nearest(vec, centers, &mut scores, UNASSIGNED);
    let mut next = *vec;
    for (value, &old) in next.0.iter_mut().zip(&centers[best].0) {
        *value += old * counts[best] as f32;
    }
    if next.l2_normalize_in_place() {
        centers[best] = next;
    }
    counts[best] = counts[best].saturating_add(1);
    best as u32
}

struct Neighbor {
    id: i64,
    similarity: f32,
}

impl Ord for Neighbor {
    fn cmp(&self, other: &Self) -> Ordering {
        self.similarity
            .total_cmp(&other.similarity)
            .then_with(|| other.id.cmp(&self.id))
    }
}

impl PartialOrd for Neighbor {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Neighbor {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Neighbor {}

pub fn build_one_hop_edges(
    vectors: &[Row512],
    doc_ids: &[i64],
    scopes: &[String],
    labels: &[u32],
    related: &[Vec<u32>],
    related_rev: &[Vec<u32>],
    max_edges_per_node: usize,
) -> Vec<(i64, i64, f32)> {
    assert_eq!(vectors.len(), doc_ids.len());
    assert_eq!(vectors.len(), scopes.len());
    assert_eq!(vectors.len(), labels.len());
    let limit = max_edges_per_node.min(vectors.len().saturating_sub(1));
    if limit == 0 {
        return Vec::new();
    }

    let mut members = HashMap::<(u32, &str), Vec<usize>>::new();
    for (i, (&cluster, scope)) in labels.iter().zip(scopes).enumerate() {
        members
            .entry((cluster, scope.as_str()))
            .or_default()
            .push(i);
    }

    // Dense slots also support sparse labels outside the adjacency tables.
    let mut clusters = labels.to_vec();
    clusters.sort_unstable();
    clusters.dedup();
    let neighborhoods: Vec<Vec<u32>> = clusters
        .iter()
        .map(|&cluster| {
            let mut neighbors = vec![cluster];
            for table in [related, related_rev] {
                if let Some(row) = table.get(cluster as usize) {
                    neighbors.extend_from_slice(row);
                }
            }
            neighbors.sort_unstable();
            neighbors.dedup();
            neighbors
        })
        .collect();

    // All members of a (cluster, scope) group share the same quotas.
    let mut plans = Vec::with_capacity(members.len());
    let mut node_plans = vec![0; vectors.len()];
    for (&(cluster, scope), own_members) in &members {
        let slot = clusters.binary_search(&cluster).unwrap();
        let plan = EdgePlan::new(cluster, scope, &neighborhoods[slot], &members);
        for &i in own_members {
            node_plans[i] = plans.len();
        }
        plans.push(plan);
    }

    let build_block = |start: usize, end: usize| {
        let mut edges = Vec::with_capacity((end - start) * limit.min(8));
        let mut top =
            BinaryHeap::<Reverse<Neighbor>>::with_capacity(limit.min(MAX_EDGE_CANDIDATES));
        let mut cand_vecs = Vec::with_capacity(MAX_EDGE_CANDIDATES);
        let mut cand_ids = Vec::with_capacity(MAX_EDGE_CANDIDATES);
        let mut cand_scores = [0.0; MAX_EDGE_CANDIDATES];

        for i in start..end {
            let src_id = doc_ids[i];
            let plan = &plans[node_plans[i]];
            let mut offer = |dst_id, similarity: f32| {
                if !similarity.is_finite() || similarity <= MIN_EDGE_SIMILARITY {
                    return;
                }
                let candidate = Neighbor {
                    id: dst_id,
                    similarity,
                };
                if top.len() < limit {
                    top.push(Reverse(candidate));
                } else if let Some(mut worst) = top.peek_mut() {
                    if candidate > worst.0 {
                        *worst = Reverse(candidate);
                    }
                }
            };

            if plan.exact {
                // The four-row kernel uses a different floating-point reduction order.
                // Keep the original scores and threshold decisions for exhaustive searches.
                for group in &plan.groups {
                    for &j in group.members {
                        if src_id != doc_ids[j] {
                            offer(doc_ids[j], dot512(&vectors[i], &vectors[j]));
                        }
                    }
                }
            } else {
                cand_vecs.clear();
                cand_ids.clear();
                let mut random = Random::new((i as u64).wrapping_add(1));
                for group in &plan.groups {
                    let own_index = if group.own {
                        group.members.binary_search(&i).unwrap()
                    } else {
                        group.members.len()
                    };
                    let size = group.members.len() - usize::from(group.own);
                    for sample in 0..group.quota {
                        // Draw once per stratum without replacement, skipping the source index.
                        let start = sample * size / group.quota;
                        let end = (sample + 1) * size / group.quota;
                        let draw = start + random.index(end - start);
                        let j = group.members[draw + usize::from(draw >= own_index)];
                        if src_id != doc_ids[j] {
                            cand_ids.push(doc_ids[j]);
                            cand_vecs.push(vectors[j]);
                        }
                    }
                }
                gemv_1x4(&vectors[i], &cand_vecs, &mut cand_scores);
                for (&dst_id, &similarity) in cand_ids.iter().zip(&cand_scores) {
                    offer(dst_id, similarity);
                }
            }

            let start = edges.len();
            while let Some(Reverse(neighbor)) = top.pop() {
                edges.push((src_id, neighbor.id, neighbor.similarity));
            }
            edges[start..].reverse();
        }
        edges
    };

    let n = vectors.len();
    if n < 256 {
        return build_block(0, n);
    }
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8);
    std::thread::scope(|scope| {
        let blocks: Vec<_> = (0..workers)
            .map(|worker| {
                scope.spawn(move || build_block(worker * n / workers, (worker + 1) * n / workers))
            })
            .collect();
        let mut blocks = blocks.into_iter();
        let mut edges = blocks.next().unwrap().join().unwrap();
        for block in blocks {
            edges.extend(block.join().unwrap());
        }
        edges
    })
}

struct EdgeGroup<'a> {
    members: &'a [usize],
    own: bool,
    quota: usize,
}

struct EdgePlan<'a> {
    groups: Vec<EdgeGroup<'a>>,
    exact: bool,
}

impl<'a> EdgePlan<'a> {
    fn new(
        cluster: u32,
        scope: &'a str,
        neighborhood: &[u32],
        members: &'a HashMap<(u32, &str), Vec<usize>>,
    ) -> Self {
        let mut groups: Vec<_> = neighborhood
            .iter()
            .filter_map(|&neighbor| {
                let members = members.get(&(neighbor, scope))?;
                let own = neighbor == cluster;
                let size = members.len() - usize::from(own);
                (size > 0).then_some(EdgeGroup {
                    members,
                    own,
                    quota: size,
                })
            })
            .collect();
        let total: usize = groups.iter().map(|group| group.quota).sum();
        let exact = total <= MAX_EDGE_CANDIDATES;
        if !exact {
            // When there are more groups than slots, retain the home group first,
            // then the largest neighbors. Equal sizes retain cluster order.
            if groups.len() > MAX_EDGE_CANDIDATES {
                groups.sort_by_key(|group| (Reverse(group.own), Reverse(group.quota)));
                groups.truncate(MAX_EDGE_CANDIDATES);
                for group in &mut groups {
                    group.quota = 1;
                }
            } else {
                // Reserve one draw per group and apportion the remaining slots
                // by remaining group capacity, rounding by largest remainder.
                let remaining = MAX_EDGE_CANDIDATES - groups.len();
                let capacity = total - groups.len();
                let mut remainders = Vec::with_capacity(groups.len());
                let mut unassigned = remaining;
                for (index, group) in groups.iter_mut().enumerate() {
                    let weight = (group.quota - 1) * remaining;
                    let extra = weight / capacity;
                    group.quota = 1 + extra;
                    unassigned -= extra;
                    remainders.push((Reverse(weight % capacity), Reverse(group.own), index));
                }
                remainders.sort_unstable();
                for &(_, _, index) in &remainders[..unassigned] {
                    groups[index].quota += 1;
                }
            }
        }
        Self { groups, exact }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(values: &[f32]) -> Row512 {
        let mut row = ZERO_ROW;
        row.0[..values.len()].copy_from_slice(values);
        assert!(row.l2_normalize_in_place());
        row
    }

    fn assert_assignments(vectors: &[Row512], fit: &KMeansResult) {
        assert_eq!(fit.labels.len(), vectors.len());
        assert_eq!(fit.centers.len(), fit.k);
        let mut counts = vec![0; fit.k];
        for (vector, &cluster) in vectors.iter().zip(&fit.labels) {
            let cluster = cluster as usize;
            counts[cluster] += 1;
            let similarity = dot512(vector, &fit.centers[cluster]);
            assert!(
                fit.centers
                    .iter()
                    .all(|center| dot512(vector, center) <= similarity + 1e-6)
            );
        }
        assert_eq!(counts, fit.counts);
        for center in &fit.centers {
            assert!((dot512(center, center) - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn stepped_k_thresholds_rounding_and_clamp() {
        for (n, expected) in [
            (0, 0),
            (1, 1),
            (63, 1),
            (64, 8),
            (288, 8),
            (289, 9),
            (10_000, 50),
            (100_000, 158),
            (261_120, 255),
            (261_121, 256),
            (usize::MAX, 256),
        ] {
            assert_eq!(stepped_k(n), expected, "n = {n}");
        }
    }

    #[test]
    fn exact_fit_converges_to_unit_centroids_and_is_reproducible() {
        let vectors = [
            unit(&[1.0, 0.0, 0.1]),
            unit(&[1.0, 0.0, -0.1]),
            unit(&[1.0]),
            unit(&[0.0, 1.0, 0.1]),
            unit(&[0.0, 1.0, -0.1]),
            unit(&[0.0, 1.0]),
        ];
        let fit = spherical_kmeans_fit(&vectors, 2, 42);
        assert_assignments(&vectors, &fit);
        assert_eq!(fit.counts, [3, 3]);
        assert_eq!(fit.labels[..3], [fit.labels[0]; 3]);
        assert_eq!(fit.labels[3..], [fit.labels[3]; 3]);
        assert_ne!(fit.labels[0], fit.labels[3]);
        assert_eq!(fit.centers[fit.labels[0] as usize], unit(&[1.0]));
        assert_eq!(fit.centers[fit.labels[3] as usize], unit(&[0.0, 1.0]));

        let repeat = spherical_kmeans_fit(&vectors, 2, 42);
        assert_eq!(fit.centers, repeat.centers);
        assert_eq!(fit.labels, repeat.labels);
        assert_eq!(fit.counts, repeat.counts);
    }

    #[test]
    fn exact_fit_rebirth_splits_a_cluster_of_identical_vectors() {
        let vectors = [unit(&[1.0]); 5];
        let fit = spherical_kmeans_fit(&vectors, 3, 0);
        assert_assignments(&vectors, &fit);
        assert_eq!(fit.centers, [vectors[0]; 3]);
        assert_eq!(fit.counts, [3, 1, 1]);
        assert_eq!(fit.labels, [1, 2, 0, 0, 0]);
    }

    #[test]
    fn empty_fit_and_k_bounds() {
        let vector = unit(&[1.0]);
        for fit in [
            spherical_kmeans_fit(&[], 3, 42),
            spherical_kmeans_fit(&[vector], 0, 42),
        ] {
            assert_eq!(fit.k, 0);
            assert!(fit.centers.is_empty() && fit.labels.is_empty() && fit.counts.is_empty());
            assert!(fit.related.is_empty() && fit.related_rev.is_empty());
        }
        let fit = spherical_kmeans_fit(&[vector], 4, 42);
        assert_eq!(fit.k, 1);
        assert_assignments(&[vector], &fit);
        assert!(fit.related.is_empty() && fit.related_rev.is_empty());
    }

    #[test]
    fn minibatch_fit_assigns_and_counts_the_entire_dataset() {
        let mut vectors = vec![unit(&[1.0]); 12_000];
        vectors.resize(EXACT_LIMIT + 1, unit(&[0.0, 1.0]));
        let fit = spherical_kmeans_fit(&vectors, 2, 42);
        assert_assignments(&vectors, &fit);
        assert_eq!(fit.counts[fit.labels[0] as usize], 12_000);
        assert_eq!(fit.counts[fit.labels[12_000] as usize], 8_001);
    }

    #[test]
    fn related_lists_rank_cosine_and_reverse_every_directed_entry() {
        let centers = [
            unit(&[1.0]),
            unit(&[3.0, 1.0]),
            unit(&[0.0, 1.0]),
            unit(&[-1.0]),
        ];
        let (related, reverse) = build_related_clusters(&centers, 1);
        assert_eq!(related, [vec![1], vec![0], vec![1], vec![2]]);
        assert_eq!(reverse, [vec![1], vec![0, 2], vec![3], vec![]]);

        for top_m in [0, 1, 2, 6] {
            let (related, reverse) = build_related_clusters(&centers, top_m);
            for (a, row) in related.iter().enumerate() {
                assert_eq!(row.len(), top_m.min(centers.len() - 1));
                assert!(!row.contains(&(a as u32)));
                for (b, inverse) in reverse.iter().enumerate() {
                    assert_eq!(row.contains(&(b as u32)), inverse.contains(&(a as u32)));
                }
            }
        }
    }

    #[test]
    fn online_update_routes_and_applies_the_weighted_unit_mean() {
        let a = unit(&[1.0]);
        let b = unit(&[0.0, 1.0]);
        let incoming = unit(&[0.6, 0.8]);
        let mut centers = [a, b];
        let mut counts = [7, 2];
        assert_eq!(
            online_assign_and_update(&incoming, &mut centers, &mut counts),
            1
        );
        assert_eq!(counts, [7, 3]);
        assert_eq!(centers[0], a);
        let expected = unit(&[0.6, 2.8]);
        assert!((centers[1].0[0] - expected.0[0]).abs() < 1e-6);
        assert!((centers[1].0[1] - expected.0[1]).abs() < 1e-6);

        counts[1] = 0;
        assert_eq!(
            online_assign_and_update(&incoming, &mut centers, &mut counts),
            1
        );
        assert_eq!(counts, [7, 1]);
        assert!((dot512(&centers[1], &incoming) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn one_hop_uses_both_cluster_directions_and_enforces_scope_and_threshold() {
        let a = unit(&[1.0]);
        let vectors = [a, unit(&[0.8, 0.6]), a, a, unit(&[0.0, 1.0])];
        let ids = [10, 20, 30, 40, 50];
        let scopes = ["shared", "shared", "private", "shared", "shared"].map(String::from);
        let labels = [0, 1, 0, 2, 0];
        let related = [vec![1], vec![], vec![]];
        let reverse = [vec![], vec![0], vec![]];
        let edges = build_one_hop_edges(&vectors, &ids, &scopes, &labels, &related, &reverse, 6);
        assert!(edges.iter().all(|&(src, dst, _)| src != dst));
        let pairs: Vec<_> = edges.iter().map(|&(src, dst, _)| (src, dst)).collect();
        assert_eq!(pairs, [(10, 20), (20, 10), (20, 50), (50, 20)]);
    }

    #[test]
    fn one_hop_keeps_only_top_scores_and_breaks_ties_by_document_id() {
        let a = unit(&[1.0]);
        let vectors = [a, unit(&[0.8, 0.6]), a, a];
        let ids = [10, 2, 30, 20];
        let scopes = std::array::from_fn::<_, 4, _>(|_| String::from("shared"));
        let labels = [0; 4];
        let edges = build_one_hop_edges(&vectors, &ids, &scopes, &labels, &[], &[], 2);
        assert_eq!(edges.len(), 8);
        assert_eq!(&edges[..2], &[(10, 20, 1.0), (10, 30, 1.0)]);
        assert!(build_one_hop_edges(&vectors, &ids, &scopes, &labels, &[], &[], 0).is_empty());
    }
}
