//! The ordering core, over plain indices: strongly connected components,
//! layers, PageRank. [`LearningOrder`](super::LearningOrder) and the area order
//! both run on it.

/// The damping factor of PageRank: the share of rank that follows edges.
pub(crate) const DAMPING: f64 = 0.85;

/// PageRank stops after this many rounds at most.
const MAX_ROUNDS: usize = 100;

/// PageRank stops early once no rank moves by more than this in a round.
const TOLERANCE: f64 = 1e-12;

/// Units ranked for reading.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ranked {
    /// The units in reading order.
    pub(crate) sequence: Vec<usize>,
    /// The component of each unit. Components are numbered in reading order.
    pub(crate) component: Vec<usize>,
    /// The layer of each unit: 0 for a component that depends on no other,
    /// else one more than the highest layer it depends on.
    pub(crate) layer: Vec<u32>,
    /// The PageRank of each unit over the dependency edges. The ranks sum to 1.
    pub(crate) rank: Vec<f64>,
}

/// Orders `n` units so that each comes after what it depends on.
///
/// `deps` holds `(u, v, weight)` for "u depends on v", so v is read first.
/// Self loops and repeated pairs are allowed; weights of a repeated pair add.
/// `key` breaks every tie, so the result depends on the set of edges and on
/// `key`, never on the order of `deps`.
pub(crate) fn rank<K: Ord>(n: usize, deps: &[(usize, usize, u32)], key: &[K]) -> Ranked {
    assert_eq!(key.len(), n, "one key per unit");
    let mut edges: Vec<(usize, usize, u32)> = Vec::with_capacity(deps.len());
    let mut sorted = deps.to_vec();
    sorted.sort_unstable();
    for (u, v, w) in sorted {
        match edges.last_mut() {
            Some(last) if last.0 == u && last.1 == v => last.2 = last.2.saturating_add(w),
            _ => edges.push((u, v, w)),
        }
    }

    let pr = pagerank(n, &edges);

    // Components. Their numbering is not used for reading: components are
    // ordered below by layer, rank and key only.
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(u, v, _) in &edges {
        if u != v {
            adj[u].push(v);
        }
    }
    let sccs = components(&adj);
    let mut comp_of = vec![0usize; n];
    for (c, members) in sccs.iter().enumerate() {
        for &m in members {
            comp_of[m] = c;
        }
    }

    // Layers by longest chain of dependencies, over the condensation. Tarjan
    // emits a component after every component it reaches, so in its order the
    // dependencies of a component are always settled before it.
    let mut comp_deps: Vec<Vec<usize>> = vec![Vec::new(); sccs.len()];
    for &(u, v, _) in &edges {
        let (cu, cv) = (comp_of[u], comp_of[v]);
        if cu != cv {
            comp_deps[cu].push(cv);
        }
    }
    let mut comp_layer = vec![0u32; sccs.len()];
    for c in 0..sccs.len() {
        comp_layer[c] = comp_deps[c]
            .iter()
            .map(|&d| {
                debug_assert!(d < c, "tarjan emits dependencies first");
                comp_layer[d] + 1
            })
            .max()
            .unwrap_or(0);
    }

    // Members of a component: highest rank first, then by key.
    let by_rank = |a: &usize, b: &usize| {
        pr[*b]
            .total_cmp(&pr[*a])
            .then_with(|| key[*a].cmp(&key[*b]))
    };
    let comps: Vec<Vec<usize>> = sccs
        .iter()
        .map(|members| {
            let mut m = members.clone();
            m.sort_by(by_rank);
            m
        })
        .collect();

    // Components: by layer, then the rank of their best member, then its key.
    let mut order: Vec<usize> = (0..comps.len()).collect();
    order.sort_by(|&a, &b| {
        comp_layer[a]
            .cmp(&comp_layer[b])
            .then_with(|| by_rank(&comps[a][0], &comps[b][0]))
    });

    let mut sequence = Vec::with_capacity(n);
    let mut component = vec![0usize; n];
    let mut layer = vec![0u32; n];
    for (new_c, &c) in order.iter().enumerate() {
        for &u in &comps[c] {
            component[u] = new_c;
            layer[u] = comp_layer[c];
            sequence.push(u);
        }
    }
    Ranked {
        sequence,
        component,
        layer,
        rank: pr,
    }
}

/// The strongly connected components of a graph given by adjacency lists,
/// by Tarjan's algorithm with an explicit stack, so a long chain cannot
/// overflow the thread's stack. A component is emitted after every component
/// it reaches, so the dependencies of a component always come before it.
fn components(adj: &[Vec<usize>]) -> Vec<Vec<usize>> {
    const UNSEEN: usize = usize::MAX;
    let n = adj.len();
    let mut index = vec![UNSEEN; n];
    let mut low = vec![0usize; n];
    let mut on_stack = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut next = 0usize;
    // The depth-first path: a unit and how many of its edges are done.
    let mut path: Vec<(usize, usize)> = Vec::new();
    for root in 0..n {
        if index[root] != UNSEEN {
            continue;
        }
        index[root] = next;
        low[root] = next;
        next += 1;
        stack.push(root);
        on_stack[root] = true;
        path.push((root, 0));
        while let Some(top) = path.last_mut() {
            let v = top.0;
            if let Some(&w) = adj[v].get(top.1) {
                top.1 += 1;
                if index[w] == UNSEEN {
                    index[w] = next;
                    low[w] = next;
                    next += 1;
                    stack.push(w);
                    on_stack[w] = true;
                    path.push((w, 0));
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            path.pop();
            if let Some(&(parent, _)) = path.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                let mut members = Vec::new();
                while let Some(w) = stack.pop() {
                    on_stack[w] = false;
                    members.push(w);
                    if w == v {
                        break;
                    }
                }
                out.push(members);
            }
        }
    }
    out
}

/// Weighted PageRank over "depends on" edges, so rank flows towards what many
/// things depend on. A unit with no dependency spreads its rank evenly over
/// all units. `edges` is sorted and holds each pair once.
fn pagerank(n: usize, edges: &[(usize, usize, u32)]) -> Vec<f64> {
    if n == 0 {
        return Vec::new();
    }
    let nf = n as f64;
    let mut out_weight = vec![0f64; n];
    for &(u, _, w) in edges {
        out_weight[u] += f64::from(w);
    }
    let mut rank = vec![1.0 / nf; n];
    for _ in 0..MAX_ROUNDS {
        let dangling: f64 = (0..n)
            .filter(|&u| out_weight[u] == 0.0)
            .map(|u| rank[u])
            .sum();
        let base = (1.0 - DAMPING) / nf + DAMPING * dangling / nf;
        let mut next = vec![base; n];
        for &(u, v, w) in edges {
            next[v] += DAMPING * rank[u] * f64::from(w) / out_weight[u];
        }
        let delta: f64 = rank.iter().zip(&next).map(|(a, b)| (a - b).abs()).sum();
        rank = next;
        if delta < TOLERANCE {
            break;
        }
    }
    rank
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every dependency outside a unit's own component comes before it.
    fn respects(r: &Ranked, deps: &[(usize, usize, u32)]) {
        let mut pos = vec![0; r.sequence.len()];
        for (p, &u) in r.sequence.iter().enumerate() {
            pos[u] = p;
        }
        for &(u, v, _) in deps {
            if r.component[u] != r.component[v] {
                assert!(pos[v] < pos[u], "{v} must come before {u}");
                assert!(r.layer[v] < r.layer[u]);
            }
        }
    }

    #[test]
    fn a_chain_reads_from_its_end() {
        // 0 -> 1 -> 2: 0 depends on 1, which depends on 2.
        let deps = [(0, 1, 1), (1, 2, 1)];
        let r = rank(3, &deps, &["a", "b", "c"]);
        assert_eq!(r.sequence, vec![2, 1, 0]);
        assert_eq!(r.layer, vec![2, 1, 0]);
        respects(&r, &deps);
    }

    #[test]
    fn a_cycle_is_one_component_read_by_rank() {
        // 0 <-> 1 both depend on 2; 3 depends on 0.
        let deps = [(0, 1, 1), (1, 0, 1), (0, 2, 1), (1, 2, 1), (3, 0, 1)];
        let r = rank(4, &deps, &["a", "b", "c", "d"]);
        assert_eq!(r.sequence[0], 2);
        assert_eq!(r.component[0], r.component[1]);
        assert_eq!(r.sequence[3], 3);
        respects(&r, &deps);
    }

    #[test]
    fn inside_a_layer_the_most_depended_on_comes_first() {
        // 0, 1, 2 depend on 4; 3 depends on 5. 4 and 5 share layer 0.
        let deps = [(0, 4, 1), (1, 4, 1), (2, 4, 1), (3, 5, 1)];
        let r = rank(6, &deps, &["a", "b", "c", "d", "e", "f"]);
        assert_eq!(&r.sequence[..2], &[4, 5]);
        assert!(r.rank[4] > r.rank[5]);
        let sum: f64 = r.rank.iter().sum();
        assert!((sum - 1.0).abs() < 1e-9);
    }

    #[test]
    fn edge_order_and_duplicates_do_not_matter() {
        let a = [(0, 1, 1), (1, 2, 2), (2, 0, 1), (3, 2, 1)];
        let b = [(3, 2, 1), (2, 0, 1), (1, 2, 1), (0, 1, 1), (1, 2, 1)];
        let keys = ["d", "c", "b", "a"];
        assert_eq!(rank(4, &a, &keys), rank(4, &b, &keys));
    }

    #[test]
    fn ties_fall_to_the_key() {
        let r = rank(3, &[], &["c", "a", "b"]);
        assert_eq!(r.sequence, vec![1, 2, 0]);
    }

    #[test]
    fn a_long_chain_does_not_overflow_the_stack() {
        // 200 000 units in a line, ranked on a small stack: a recursive
        // depth-first search would overflow it.
        let n = 200_000;
        let r = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || {
                let deps: Vec<(usize, usize, u32)> = (0..n - 1).map(|u| (u, u + 1, 1)).collect();
                let keys: Vec<usize> = (0..n).collect();
                rank(n, &deps, &keys)
            })
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(r.sequence[0], n - 1);
        assert_eq!(r.layer[0], (n - 1) as u32);
    }

    #[test]
    fn components_are_found() {
        // 0 -> 1 -> 2 -> 0, 2 -> 3, 4 alone.
        let adj = vec![vec![1], vec![2], vec![0, 3], vec![], vec![]];
        let mut c: Vec<Vec<usize>> = components(&adj)
            .into_iter()
            .map(|mut m| {
                m.sort_unstable();
                m
            })
            .collect();
        assert_eq!(c[0], vec![3], "a sink comes before what reaches it");
        c.sort();
        assert_eq!(c, vec![vec![0, 1, 2], vec![3], vec![4]]);
    }

    #[test]
    fn nothing_to_rank() {
        let r = rank::<u8>(0, &[], &[]);
        assert!(r.sequence.is_empty() && r.rank.is_empty());
    }

    #[test]
    fn random_graphs_respect_dependencies() {
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move |m: u64| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % m) as usize
        };
        for round in 0..200 {
            let n = 1 + next(30);
            let m = next(3 * n as u64 + 1);
            let deps: Vec<(usize, usize, u32)> = (0..m)
                .map(|_| (next(n as u64), next(n as u64), 1 + next(3) as u32))
                .collect();
            let keys: Vec<usize> = (0..n).collect();
            let r = rank(n, &deps, &keys);
            let mut seen = r.sequence.clone();
            seen.sort_unstable();
            assert_eq!(seen, keys, "round {round}: a permutation");
            respects(&r, &deps);
            // A component's members are contiguous.
            for w in r.sequence.windows(2) {
                assert!(r.component[w[0]] <= r.component[w[1]]);
            }
        }
    }
}
