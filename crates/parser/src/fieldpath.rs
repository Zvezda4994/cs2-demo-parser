//! Field paths: which field of an entity a value belongs to.
//!
//! A path such as `[3, 0, 2]` means "field 3, then child 0, then child 2". An
//! update has a list of paths, and each is coded as an edit of the one before.
//! The edits are Huffman coded, so the common ones take only a few bits. The
//! most common one, "add 1 to the last index", takes one bit.

use crate::bits::BitReader;
use crate::error::{ParseError, Result};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::sync::LazyLock;

/// Deepest nesting of fields I have seen in the format.
pub const MAX_DEPTH: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldPath {
    parts: [i32; MAX_DEPTH],
    len: u8,
}

impl FieldPath {
    pub fn new(parts: &[i32]) -> Option<Self> {
        if parts.is_empty() || parts.len() > MAX_DEPTH {
            return None;
        }
        let mut path = FieldPath { parts: [0; MAX_DEPTH], len: parts.len() as u8 };
        path.parts[..parts.len()].copy_from_slice(parts);
        Some(path)
    }

    /// The state before the first operation.
    fn start() -> Self {
        let mut parts = [0; MAX_DEPTH];
        parts[0] = -1;
        FieldPath { parts, len: 1 }
    }

    #[inline]
    pub fn parts(&self) -> &[i32] {
        &self.parts[..self.len as usize]
    }

    /// Adds to the index `up` levels above the last one.
    #[inline]
    fn add(&mut self, up: usize, amount: i32) -> Result<()> {
        let at = (self.len as usize).checked_sub(1 + up).ok_or_else(|| {
            ParseError::malformed("field path", "changed a level that is not there")
        })?;
        self.parts[at] = self.parts[at].wrapping_add(amount);
        Ok(())
    }

    #[inline]
    fn push(&mut self, value: i32) -> Result<()> {
        let at = self.len as usize;
        if at >= MAX_DEPTH {
            return Err(ParseError::malformed("field path", "too deep"));
        }
        self.parts[at] = value;
        self.len += 1;
        Ok(())
    }

    #[inline]
    fn pop(&mut self, levels: i32) -> Result<()> {
        if levels < 0 || levels >= i32::from(self.len) {
            return Err(ParseError::malformed("field path", "popped too many levels"));
        }
        self.len -= levels as u8;
        Ok(())
    }

    fn pop_all_but_one(&mut self) {
        self.len = 1;
    }
}

impl std::fmt::Debug for FieldPath {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:?}", self.parts())
    }
}

/// The operations. The name says what happens: "left" is the current last
/// index, "right" is a new level that gets pushed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    PlusOne,
    PlusTwo,
    PlusThree,
    PlusFour,
    PlusN,
    PushOneLeftDeltaZeroRightZero,
    PushOneLeftDeltaZeroRightNonZero,
    PushOneLeftDeltaOneRightZero,
    PushOneLeftDeltaOneRightNonZero,
    PushOneLeftDeltaNRightZero,
    PushOneLeftDeltaNRightNonZero,
    PushOneLeftDeltaNRightNonZeroPack6Bits,
    PushOneLeftDeltaNRightNonZeroPack8Bits,
    PushTwoLeftDeltaZero,
    PushTwoPack5LeftDeltaZero,
    PushThreeLeftDeltaZero,
    PushThreePack5LeftDeltaZero,
    PushTwoLeftDeltaOne,
    PushTwoPack5LeftDeltaOne,
    PushThreeLeftDeltaOne,
    PushThreePack5LeftDeltaOne,
    PushTwoLeftDeltaN,
    PushTwoPack5LeftDeltaN,
    PushThreeLeftDeltaN,
    PushThreePack5LeftDeltaN,
    PushN,
    PushNAndNonTopological,
    PopOnePlusOne,
    PopOnePlusN,
    PopAllButOnePlusOne,
    PopAllButOnePlusN,
    PopAllButOnePlusNPack3Bits,
    PopAllButOnePlusNPack6Bits,
    PopNPlusOne,
    PopNPlusN,
    PopNAndNonTopographical,
    NonTopoComplex,
    NonTopoPenultimatePlusOne,
    NonTopoComplexPack4Bits,
    FieldPathEncodeFinish,
}

/// Each operation with its weight. The weights are part of the protocol: the
/// game builds its Huffman tree from the same numbers in the same order.
const OPS: [(Op, u32); 40] = [
    (Op::PlusOne, 36271),
    (Op::PlusTwo, 10334),
    (Op::PlusThree, 1375),
    (Op::PlusFour, 646),
    (Op::PlusN, 4128),
    (Op::PushOneLeftDeltaZeroRightZero, 35),
    (Op::PushOneLeftDeltaZeroRightNonZero, 3),
    (Op::PushOneLeftDeltaOneRightZero, 521),
    (Op::PushOneLeftDeltaOneRightNonZero, 2942),
    (Op::PushOneLeftDeltaNRightZero, 560),
    (Op::PushOneLeftDeltaNRightNonZero, 471),
    (Op::PushOneLeftDeltaNRightNonZeroPack6Bits, 10530),
    (Op::PushOneLeftDeltaNRightNonZeroPack8Bits, 251),
    (Op::PushTwoLeftDeltaZero, 0),
    (Op::PushTwoPack5LeftDeltaZero, 0),
    (Op::PushThreeLeftDeltaZero, 0),
    (Op::PushThreePack5LeftDeltaZero, 0),
    (Op::PushTwoLeftDeltaOne, 0),
    (Op::PushTwoPack5LeftDeltaOne, 0),
    (Op::PushThreeLeftDeltaOne, 0),
    (Op::PushThreePack5LeftDeltaOne, 0),
    (Op::PushTwoLeftDeltaN, 0),
    (Op::PushTwoPack5LeftDeltaN, 0),
    (Op::PushThreeLeftDeltaN, 0),
    (Op::PushThreePack5LeftDeltaN, 0),
    (Op::PushN, 0),
    (Op::PushNAndNonTopological, 310),
    (Op::PopOnePlusOne, 2),
    (Op::PopOnePlusN, 0),
    (Op::PopAllButOnePlusOne, 1837),
    (Op::PopAllButOnePlusN, 149),
    (Op::PopAllButOnePlusNPack3Bits, 300),
    (Op::PopAllButOnePlusNPack6Bits, 634),
    (Op::PopNPlusOne, 0),
    (Op::PopNPlusN, 0),
    (Op::PopNAndNonTopographical, 1),
    (Op::NonTopoComplex, 76),
    (Op::NonTopoPenultimatePlusOne, 271),
    (Op::NonTopoComplexPack4Bits, 99),
    (Op::FieldPathEncodeFinish, 25474),
];

#[derive(Clone, Copy)]
enum Node {
    Leaf(Op),
    /// Children for a 0 bit and a 1 bit, as indexes into the node list.
    Branch(usize, usize),
}

struct HuffmanTree {
    nodes: Vec<Node>,
    root: usize,
    /// For each possible value of the next `TABLE_BITS` bits: the operation they
    /// start with and the length of its code. None if the code is longer.
    table: Vec<Option<(Op, u8)>>,
}

/// Codes of up to 11 bits cover all operations with a weight above 35.
const TABLE_BITS: u32 = 11;

static TREE: LazyLock<HuffmanTree> = LazyLock::new(HuffmanTree::build);

impl HuffmanTree {
    /// Normal Huffman construction: keep joining the two lightest nodes.
    ///
    /// The tie break decides the codes, so it has to match the game: of two
    /// nodes with the same weight, the one created later goes first. A weight of
    /// 0 counts as 1. The node list doubles as the creation order.
    fn build() -> Self {
        let mut nodes: Vec<Node> = OPS.iter().map(|&(op, _)| Node::Leaf(op)).collect();
        let mut heap: BinaryHeap<(Reverse<u32>, usize)> =
            OPS.iter().enumerate().map(|(i, &(_, weight))| (Reverse(weight.max(1)), i)).collect();
        let mut root = 0;
        while let Some((Reverse(weight_a), a)) = heap.pop() {
            root = a;
            if let Some((Reverse(weight_b), b)) = heap.pop() {
                nodes.push(Node::Branch(a, b));
                heap.push((Reverse(weight_a + weight_b), nodes.len() - 1));
            }
        }
        let mut tree = HuffmanTree { nodes, root, table: Vec::new() };
        tree.table = (0..1 << TABLE_BITS)
            .map(|bits| Some(tree.walk(bits)).filter(|(_, len)| u32::from(*len) <= TABLE_BITS))
            .collect();
        tree
    }

    #[inline]
    fn read(&self, r: &mut BitReader) -> Result<Op> {
        let bits = r.peek();
        let known = self.table[bits as usize & ((1 << TABLE_BITS) - 1)];
        let (op, len) = known.unwrap_or_else(|| self.walk(bits));
        r.skip(len.into())?;
        Ok(op)
    }

    /// Follows the bits through the tree to an operation. Also returns how many
    /// bits that took.
    fn walk(&self, mut bits: u64) -> (Op, u8) {
        let mut used = 0;
        let mut at = self.root;
        loop {
            match self.nodes[at] {
                Node::Leaf(op) => return (op, used),
                Node::Branch(zero, one) => {
                    at = if bits & 1 == 0 { zero } else { one };
                    bits >>= 1;
                    used += 1;
                }
            }
        }
    }
}

/// Reads all paths of one update into `out`. The list is cleared first.
pub fn read_field_paths(r: &mut BitReader, out: &mut Vec<FieldPath>) -> Result<()> {
    out.clear();
    let tree = &*TREE;
    let mut path = FieldPath::start();
    loop {
        let op = tree.read(r)?;
        if op == Op::FieldPathEncodeFinish {
            return Ok(());
        }
        apply(op, &mut path, r)?;
        out.push(path);
    }
}

fn apply(op: Op, p: &mut FieldPath, r: &mut BitReader) -> Result<()> {
    match op {
        Op::PlusOne => p.add(0, 1),
        Op::PlusTwo => p.add(0, 2),
        Op::PlusThree => p.add(0, 3),
        Op::PlusFour => p.add(0, 4),
        Op::PlusN => p.add(0, r.ubitvar_fp()?.wrapping_add(5)),

        Op::PushOneLeftDeltaZeroRightZero => p.push(0),
        Op::PushOneLeftDeltaZeroRightNonZero => p.push(r.ubitvar_fp()?),
        Op::PushOneLeftDeltaOneRightZero => {
            p.add(0, 1)?;
            p.push(0)
        }
        Op::PushOneLeftDeltaOneRightNonZero => {
            p.add(0, 1)?;
            p.push(r.ubitvar_fp()?)
        }
        Op::PushOneLeftDeltaNRightZero => {
            p.add(0, r.ubitvar_fp()?)?;
            p.push(0)
        }
        Op::PushOneLeftDeltaNRightNonZero => {
            p.add(0, r.ubitvar_fp()?.wrapping_add(2))?;
            p.push(r.ubitvar_fp()?.wrapping_add(1))
        }
        Op::PushOneLeftDeltaNRightNonZeroPack6Bits => {
            p.add(0, r.bits(3)? as i32 + 2)?;
            p.push(r.bits(3)? as i32 + 1)
        }
        Op::PushOneLeftDeltaNRightNonZeroPack8Bits => {
            p.add(0, r.bits(4)? as i32 + 2)?;
            p.push(r.bits(4)? as i32 + 1)
        }

        Op::PushTwoLeftDeltaZero => push_fp(p, r, 2),
        Op::PushThreeLeftDeltaZero => push_fp(p, r, 3),
        Op::PushTwoPack5LeftDeltaZero => push_5bit(p, r, 2),
        Op::PushThreePack5LeftDeltaZero => push_5bit(p, r, 3),
        Op::PushTwoLeftDeltaOne => {
            p.add(0, 1)?;
            push_fp(p, r, 2)
        }
        Op::PushThreeLeftDeltaOne => {
            p.add(0, 1)?;
            push_fp(p, r, 3)
        }
        Op::PushTwoPack5LeftDeltaOne => {
            p.add(0, 1)?;
            push_5bit(p, r, 2)
        }
        Op::PushThreePack5LeftDeltaOne => {
            p.add(0, 1)?;
            push_5bit(p, r, 3)
        }
        Op::PushTwoLeftDeltaN => {
            p.add(0, (r.ubitvar()? as i32).wrapping_add(2))?;
            push_fp(p, r, 2)
        }
        Op::PushThreeLeftDeltaN => {
            p.add(0, (r.ubitvar()? as i32).wrapping_add(2))?;
            push_fp(p, r, 3)
        }
        Op::PushTwoPack5LeftDeltaN => {
            p.add(0, (r.ubitvar()? as i32).wrapping_add(2))?;
            push_5bit(p, r, 2)
        }
        Op::PushThreePack5LeftDeltaN => {
            p.add(0, (r.ubitvar()? as i32).wrapping_add(2))?;
            push_5bit(p, r, 3)
        }
        Op::PushN => {
            let count = r.ubitvar()?;
            p.add(0, r.ubitvar()? as i32)?;
            push_fp(p, r, count)
        }
        Op::PushNAndNonTopological => {
            change_any(p, r, |r| Ok((r.signed_varint()? as i32).wrapping_add(1)))?;
            let count = r.ubitvar()?;
            push_fp(p, r, count)
        }

        Op::PopOnePlusOne => {
            p.pop(1)?;
            p.add(0, 1)
        }
        Op::PopOnePlusN => {
            p.pop(1)?;
            p.add(0, r.ubitvar_fp()?.wrapping_add(1))
        }
        Op::PopAllButOnePlusOne => {
            p.pop_all_but_one();
            p.add(0, 1)
        }
        Op::PopAllButOnePlusN => {
            p.pop_all_but_one();
            p.add(0, r.ubitvar_fp()?.wrapping_add(1))
        }
        Op::PopAllButOnePlusNPack3Bits => {
            p.pop_all_but_one();
            p.add(0, r.bits(3)? as i32 + 1)
        }
        Op::PopAllButOnePlusNPack6Bits => {
            p.pop_all_but_one();
            p.add(0, r.bits(6)? as i32 + 1)
        }
        Op::PopNPlusOne => {
            p.pop(r.ubitvar_fp()?)?;
            p.add(0, 1)
        }
        Op::PopNPlusN => {
            p.pop(r.ubitvar_fp()?)?;
            p.add(0, r.signed_varint()? as i32)
        }
        Op::PopNAndNonTopographical => {
            p.pop(r.ubitvar_fp()?)?;
            change_any(p, r, |r| Ok(r.signed_varint()? as i32))
        }

        Op::NonTopoComplex => change_any(p, r, |r| Ok(r.signed_varint()? as i32)),
        Op::NonTopoPenultimatePlusOne => p.add(1, 1),
        Op::NonTopoComplexPack4Bits => change_any(p, r, |r| Ok(r.bits(4)? as i32 - 7)),

        // The caller stops before this.
        Op::FieldPathEncodeFinish => Ok(()),
    }
}

fn push_fp(p: &mut FieldPath, r: &mut BitReader, count: u32) -> Result<()> {
    for _ in 0..count {
        p.push(r.ubitvar_fp()?)?;
    }
    Ok(())
}

fn push_5bit(p: &mut FieldPath, r: &mut BitReader, count: u32) -> Result<()> {
    for _ in 0..count {
        p.push(r.bits(5)? as i32)?;
    }
    Ok(())
}

/// For each level, one bit says whether that level changes.
fn change_any(
    p: &mut FieldPath,
    r: &mut BitReader,
    amount: impl Fn(&mut BitReader) -> Result<i32>,
) -> Result<()> {
    for level in 0..p.len as usize {
        if r.bool()? {
            p.parts[level] = p.parts[level].wrapping_add(amount(r)?);
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Collects the code of every operation as a string of bits.
    fn codes() -> Vec<(Op, String)> {
        fn walk(tree: &HuffmanTree, at: usize, code: String, out: &mut Vec<(Op, String)>) {
            match tree.nodes[at] {
                Node::Leaf(op) => out.push((op, code)),
                Node::Branch(zero, one) => {
                    walk(tree, zero, format!("{code}0"), out);
                    walk(tree, one, format!("{code}1"), out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&TREE, TREE.root, String::new(), &mut out);
        out
    }

    #[test]
    fn common_operations_have_short_codes() {
        let codes = codes();
        let code = |op: Op| codes.iter().find(|(o, _)| *o == op).unwrap().1.clone();
        assert_eq!(codes.len(), 40);
        assert_eq!(code(Op::PlusOne), "0");
        assert_eq!(code(Op::FieldPathEncodeFinish), "10");
        // read() looks at most at the 57 bits that peek() promises.
        assert!(codes.iter().all(|(_, c)| c.len() < 57));
    }

    #[test]
    fn table_and_tree_agree() {
        for (op, code) in codes() {
            // The code, and after it only ones.
            let mut bits = !0u64;
            for (i, _) in code.chars().enumerate().filter(|(_, c)| *c == '0') {
                bits &= !(1 << i);
            }
            let data = bits.to_le_bytes();
            let mut r = BitReader::new(&data);
            assert_eq!(TREE.read(&mut r).unwrap(), op);
            assert_eq!(r.position(), code.len());
        }
    }

    #[test]
    fn reads_a_list_of_paths() {
        // PlusOne, PlusOne, Finish = 0 0 1 0
        let mut paths = Vec::new();
        read_field_paths(&mut BitReader::new(&[0b0100]), &mut paths).unwrap();
        let parts: Vec<_> = paths.iter().map(|p| p.parts().to_vec()).collect();
        assert_eq!(parts, [vec![0], vec![1]]);
    }

    #[test]
    fn bad_operations_are_errors() {
        let mut p = FieldPath::start();
        assert!(p.pop(1).is_err());
        assert!(p.pop(-1).is_err());
        assert!(p.add(1, 1).is_err());
        for _ in 1..MAX_DEPTH {
            p.push(0).unwrap();
        }
        assert!(p.push(0).is_err());
    }

    #[test]
    fn endless_input_is_an_error() {
        let mut paths = Vec::new();
        assert!(read_field_paths(&mut BitReader::new(&[0; 4]), &mut paths).is_err());
    }
}
