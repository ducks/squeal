use crate::sql::float8::Float8;

// GiST sorts point keys by interleaving the ordered IEEE single-precision
// representations. The rectangles themselves retain double precision.
pub(super) fn morton([x, y]: [f64; 2]) -> u64 {
    fn sortable(value: f64) -> u32 {
        let bits = (value as f32).to_bits();
        if value.is_nan() {
            u32::MAX
        } else if value.is_sign_negative() {
            !bits
        } else {
            bits | (1 << 31)
        }
    }
    let (x, y) = (sortable(x) as u64, sortable(y) as u64);
    (0..32).fold(0, |z, i| {
        z | (((x >> i) & 1) << (2 * i)) | (((y >> i) & 1) << (2 * i + 1))
    })
}

struct Node {
    distance: Option<Float8>,
    level: usize,
    slot: usize,
    child: Option<usize>,
    sibling: Option<usize>,
}

impl Node {
    fn priority(&self) -> (bool, Option<Float8>, bool) {
        // Tuples precede internal pages at equal distance.
        (self.distance.is_none(), self.distance, self.level != 0)
    }
}

// Arena indices keep the heap iterative even for many identical keys.
#[derive(Default)]
pub(super) struct Queue {
    nodes: Vec<Node>,
    root: Option<usize>,
    pairs: Vec<usize>,
}
impl Queue {
    fn merge(&mut self, mut a: usize, mut b: usize) -> usize {
        if self.nodes[b].priority() < self.nodes[a].priority() {
            std::mem::swap(&mut a, &mut b)
        }
        self.nodes[b].sibling = self.nodes[a].child;
        self.nodes[a].child = Some(b);
        a
    }
    pub(super) fn push(&mut self, distance: Option<Float8>, level: usize, slot: usize) {
        let i = self.nodes.len();
        self.nodes.push(Node {
            distance,
            level,
            slot,
            child: None,
            sibling: None,
        });
        self.root = Some(match self.root {
            Some(root) => self.merge(root, i),
            None => i,
        });
    }
    pub(super) fn pop(&mut self) -> Option<(usize, usize, bool)> {
        let root = self.root.take()?;
        let mut next = self.nodes[root].child.take();
        // Pair siblings from left to right, then fold the winners from
        // right to left. Equal priorities retain the first heap's root.
        while let Some(a) = next {
            let Some(b) = self.nodes[a].sibling.take() else {
                self.pairs.push(a);
                break;
            };
            next = self.nodes[b].sibling.take();
            let winner = self.merge(a, b);
            self.pairs.push(winner)
        }
        self.root = self.pairs.pop();
        while let Some(i) = self.pairs.pop() {
            self.root = Some(self.merge(self.root.unwrap(), i));
        }
        Some((
            self.nodes[root].level,
            self.nodes[root].slot,
            self.nodes[root].distance.is_none(),
        ))
    }
}

#[test]
fn interleaved_distances_and_page_ties() {
    let mut queue = Queue::default();
    for n in (0..700).rev() {
        queue.push(Some(Float8::new((n % 13) as f64)), n % 3, n)
    }
    let mut seen = Vec::new();
    while let Some((level, slot, _)) = queue.pop() {
        seen.push((slot % 13, level != 0))
    }
    assert_eq!(seen.len(), 700);
    assert!(seen.is_sorted());
}
