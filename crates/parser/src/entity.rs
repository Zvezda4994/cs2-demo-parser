//! Entities: everything in the game world that the server keeps in sync.

use crate::bits::BitReader;
use crate::error::{ParseError, Result};
use crate::fieldpath::{read_field_paths, FieldPath};
use crate::proto::CsvcMsgPacketEntities;
use crate::schema::{Schema, Shape};
use crate::value::Value;
use std::collections::HashMap;

/// Entity indexes have 14 bits. The rest of a handle is the serial number.
const INDEX_BITS: u32 = 14;
const MAX_ENTITIES: usize = 1 << INDEX_BITS;
const SERIAL_BITS: u32 = 17;
/// Limits, so that a broken file can't use up the memory. A path of a few bits can
/// say "element 16000". In my demos an entity has up to 3,221 nodes, and all
/// entities together have about 70,000.
const MAX_ARRAY: usize = 1 << 14;
const MAX_ENTITY_NODES: usize = 1 << 16;
const MAX_NODES: usize = 1 << 21;

/// One node in the tree of field values of an entity. A node can have a value
/// and children, for example the length of a vector and its elements.
#[derive(Debug, Clone, Default)]
pub struct Node {
    pub value: Option<Value>,
    pub children: Vec<Node>,
}

impl Node {
    /// The child at an index, created if it isn't there. `count` is the number of
    /// nodes in the whole tree.
    fn child(&mut self, index: i32, count: &mut usize) -> Result<&mut Node> {
        let index = usize::try_from(index).unwrap_or(usize::MAX);
        if index >= MAX_ARRAY {
            return Err(ParseError::malformed("field path", "index out of range"));
        }
        if index >= self.children.len() {
            *count += index + 1 - self.children.len();
            if *count > MAX_ENTITY_NODES {
                return Err(ParseError::TooLarge("number of values in an entity", *count as u64));
            }
            self.children.resize_with(index + 1, Node::default);
        }
        Ok(&mut self.children[index])
    }

    /// Drops the children from `len` on.
    fn truncate(&mut self, len: usize, count: &mut usize) {
        if len < self.children.len() {
            *count -= self.children[len..].iter().map(Node::size).sum::<usize>();
            self.children.truncate(len);
        }
    }

    /// Number of nodes in this tree, with this one.
    fn size(&self) -> usize {
        1 + self.children.iter().map(Node::size).sum::<usize>()
    }

    fn get(&self, path: &FieldPath) -> Option<&Node> {
        path.parts().iter().try_fold(self, |node, &i| node.children.get(i as usize))
    }
}

#[derive(Debug, Clone)]
pub struct Entity {
    pub index: usize,
    pub serial: u32,
    pub class_id: usize,
    tree: Tree,
}

/// The values of an entity and how many nodes they have.
#[derive(Debug, Clone, Default)]
struct Tree {
    root: Node,
    count: usize,
}

impl Entity {
    pub fn get(&self, path: &FieldPath) -> Option<&Value> {
        self.tree.root.get(path)?.value.as_ref()
    }

    /// The elements of an array field.
    pub fn list(&self, path: &FieldPath) -> impl Iterator<Item = Option<&Value>> {
        self.tree
            .root
            .get(path)
            .into_iter()
            .flat_map(|n| n.children.iter().map(|c| c.value.as_ref()))
    }

    /// Calls `f` with the name and value of every field that has a value.
    pub fn for_each(&self, schema: &Schema, serializer: usize, f: &mut impl FnMut(&str, &Value)) {
        visit(&self.tree.root, schema, serializer, &mut String::new(), f);
    }
}

fn visit(
    node: &Node,
    schema: &Schema,
    serializer: usize,
    name: &mut String,
    f: &mut impl FnMut(&str, &Value),
) {
    let Some(serializer) = schema.serializers.get(serializer) else { return };
    let base = name.len();
    for (field, child) in serializer.fields.iter().zip(&node.children) {
        name.push_str(&field.name);
        if let Some(value) = &child.value {
            f(name, value);
        }
        name.push('.');
        let inside = name.len();
        match &field.shape {
            Shape::Simple(_) => {}
            Shape::FixedTable { serializer, .. } => {
                let actual = match child.value {
                    Some(Value::Table(s)) => s,
                    _ => *serializer,
                };
                visit(child, schema, actual, name, f);
            }
            Shape::FixedArray(_) | Shape::VariableArray(_) => {
                for (i, element) in child.children.iter().enumerate() {
                    if let Some(value) = &element.value {
                        name.push_str(&i.to_string());
                        f(name, value);
                        name.truncate(inside);
                    }
                }
            }
            Shape::VariableTable { serializer } => {
                for (i, element) in child.children.iter().enumerate() {
                    name.push_str(&format!("{i}."));
                    visit(element, schema, *serializer, name, f);
                    name.truncate(inside);
                }
            }
        }
        name.truncate(base);
    }
}

#[derive(Debug, Clone)]
pub struct Class {
    pub name: String,
    /// Index into `Schema::serializers`.
    pub serializer: usize,
}

#[derive(Debug, Clone)]
pub enum EntityChange {
    Created(usize),
    Updated(usize),
    /// The entity as it was before it was deleted. Its index may already belong
    /// to a new entity.
    Deleted(Box<Entity>),
}

/// The default state of each class, sent in the `instancebaseline` table.
#[derive(Debug, Default)]
pub struct Baselines {
    /// Key: class id and, if the table key had one, the baseline number.
    raw: HashMap<(usize, i32), Vec<u8>>,
    /// Decoded on first use. Most of the cost of creating an entity is here.
    decoded: HashMap<(usize, i32), Tree>,
    /// Nodes in `decoded`.
    nodes: usize,
}

impl Baselines {
    /// `key` is a class id such as "42", or "42:7" for an extra baseline.
    pub fn set(&mut self, key: &str, data: &[u8]) {
        let (class, number) = match key.split_once(':') {
            Some((class, number)) => (class.parse(), number.parse()),
            None => (key.parse(), Ok(0)),
        };
        if let (Ok(class), Ok(number)) = (class, number) {
            self.raw.insert((class, number), data.to_vec());
            if let Some(old) = self.decoded.remove(&(class, number)) {
                self.nodes -= old.count;
            }
        }
    }
}

pub struct Entities {
    slots: Vec<Option<Entity>>,
    paths: Vec<FieldPath>,
    /// Nodes in all entities.
    nodes: usize,
}

impl Default for Entities {
    fn default() -> Self {
        let mut slots = Vec::new();
        slots.resize_with(MAX_ENTITIES, || None);
        Entities { slots, paths: Vec::new(), nodes: 0 }
    }
}

/// Everything that entity decoding needs to know but does not change.
pub struct DecodeContext<'a> {
    pub schema: &'a Schema,
    pub classes: &'a [Class],
    pub class_id_bits: u32,
}

impl Entities {
    pub fn get(&self, index: usize) -> Option<&Entity> {
        self.slots.get(index)?.as_ref()
    }

    /// Looks up an entity handle. The serial number has to match, because
    /// indexes are used again after an entity is deleted.
    pub fn by_handle(&self, handle: u64) -> Option<&Entity> {
        let entity = self.get(handle_index(handle)?)?;
        // Handles only have room for some of the serial bits.
        let serial = (handle >> INDEX_BITS) as u32 & 0x3FF;
        (entity.serial & 0x3FF == serial).then_some(entity)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Entity> {
        self.slots.iter().flatten()
    }

    /// Applies one PacketEntities message.
    pub fn apply(
        &mut self,
        msg: &CsvcMsgPacketEntities,
        ctx: &DecodeContext,
        baselines: &mut Baselines,
        changes: &mut Vec<EntityChange>,
    ) -> Result<()> {
        let mut r = BitReader::new(msg.entity_data());
        let has_visibility_bits = msg.has_pvs_vis_bits_deprecated() > 0;
        let mut next_index = 0usize;

        for _ in 0..msg.updated_entries() {
            let index = next_index + r.ubitvar()? as usize;
            if index >= MAX_ENTITIES {
                return Err(ParseError::malformed(
                    "entity update",
                    format!("entity index {index}"),
                ));
            }
            next_index = index + 1;

            let leaves = r.bool()?;
            let second = r.bool()?;
            match (leaves, second) {
                (true, deleted) => {
                    // "Leaves" without "deleted" only happens when an entity is
                    // out of view of a player. GOTV sees everything.
                    if deleted {
                        if let Some(entity) = self.slots[index].take() {
                            self.nodes -= entity.tree.count;
                            changes.push(EntityChange::Deleted(Box::new(entity)));
                        }
                    }
                }
                (false, true) => {
                    self.create(index, &mut r, msg, ctx, baselines)?;
                    changes.push(EntityChange::Created(index));
                }
                (false, false) => {
                    if has_visibility_bits && r.bits(2)? & 1 != 0 {
                        continue;
                    }
                    let Entities { slots, paths, nodes } = self;
                    let entity = slots[index].as_mut().ok_or_else(|| {
                        ParseError::malformed("entity update", format!("no entity {index}"))
                    })?;
                    let serializer = class(ctx, entity.class_id)?.serializer;
                    // Take it out of the sum and put it back with the new count,
                    // also if there was an error.
                    *nodes -= entity.tree.count;
                    let result =
                        read_fields(&mut entity.tree, serializer, ctx.schema, &mut r, paths);
                    *nodes += entity.tree.count;
                    result?;
                    check_nodes(*nodes)?;
                    changes.push(EntityChange::Updated(index));
                }
            }
        }
        // If one field was decoded with the wrong size, everything after it is
        // garbage, and it is very unlikely that the end still lines up. So this
        // is a cheap check on the whole decoder.
        if r.bits_left() >= 8 {
            return Err(ParseError::malformed(
                "entity update",
                format!("{} bits were not used", r.bits_left()),
            ));
        }
        Ok(())
    }

    fn create(
        &mut self,
        index: usize,
        r: &mut BitReader,
        msg: &CsvcMsgPacketEntities,
        ctx: &DecodeContext,
        baselines: &mut Baselines,
    ) -> Result<()> {
        let class_id = r.bits(ctx.class_id_bits)? as usize;
        let serial = r.bits(SERIAL_BITS)?;
        // A number I have no use for. It is there in every build I tested.
        r.varint()?;
        let serializer = class(ctx, class_id)?.serializer;

        let number = msg
            .alternate_baselines
            .iter()
            .find(|b| b.entity_index() as usize == index)
            .map_or(0, |b| b.baseline_index());
        let key = (class_id, number);
        if !baselines.decoded.contains_key(&key) {
            let mut tree = Tree::default();
            if let Some(raw) = baselines.raw.get(&key) {
                let mut r = BitReader::new(raw);
                read_fields(&mut tree, serializer, ctx.schema, &mut r, &mut self.paths)?;
            }
            baselines.nodes += tree.count;
            check_nodes(baselines.nodes)?;
            baselines.decoded.insert(key, tree);
        }
        let mut tree = baselines.decoded.get(&key).cloned().unwrap_or_default();
        read_fields(&mut tree, serializer, ctx.schema, r, &mut self.paths)?;
        self.nodes += tree.count;
        let old = self.slots[index].replace(Entity { index, serial, class_id, tree });
        self.nodes -= old.map_or(0, |e| e.tree.count);
        check_nodes(self.nodes)
    }
}

fn check_nodes(nodes: usize) -> Result<()> {
    if nodes > MAX_NODES {
        return Err(ParseError::TooLarge("number of values in all entities", nodes as u64));
    }
    Ok(())
}

/// The entity index in a handle, or None for the "no entity" handle.
pub fn handle_index(handle: u64) -> Option<usize> {
    let index = handle as usize & (MAX_ENTITIES - 1);
    // An invalid handle has all bits set.
    (handle as u32 & 0xFF_FFFF != 0xFF_FFFF && index != MAX_ENTITIES - 1).then_some(index)
}

fn class<'a>(ctx: &'a DecodeContext, id: usize) -> Result<&'a Class> {
    ctx.classes.get(id).ok_or_else(|| ParseError::malformed("entity", format!("no class {id}")))
}

/// Reads a list of paths and then a value for each of them.
fn read_fields(
    tree: &mut Tree,
    serializer: usize,
    schema: &Schema,
    r: &mut BitReader,
    paths: &mut Vec<FieldPath>,
) -> Result<()> {
    read_field_paths(r, paths)?;
    for path in paths.iter() {
        read_field(tree, serializer, schema, r, path.parts())
            .map_err(|e| describe(e, schema, serializer, path))?;
    }
    Ok(())
}

#[cold]
fn describe(e: ParseError, schema: &Schema, serializer: usize, path: &FieldPath) -> ParseError {
    let name = schema.serializers.get(serializer).map_or("?", |s| &s.name);
    ParseError::malformed("entity field", format!("{name} {path:?}: {e}"))
}

/// Walks down the schema and the value tree at the same time, then decodes.
fn read_field(
    tree: &mut Tree,
    mut serializer: usize,
    schema: &Schema,
    r: &mut BitReader,
    mut path: &[i32],
) -> Result<()> {
    let bad = |what: &str| ParseError::malformed("field path", what);
    let Tree { root, count } = tree;
    let mut node = root;
    loop {
        let [index, rest @ ..] = path else { return Err(bad("ends at a struct in a list")) };
        let field = schema
            .serializers
            .get(serializer)
            .and_then(|s| s.fields.get(*index as usize))
            .ok_or_else(|| bad("no such field"))?;
        node = node.child(*index, count)?;

        match (&field.shape, rest) {
            (Shape::Simple(decoder), []) => {
                node.value = Some(decoder.read(r)?);
                return Ok(());
            }
            (Shape::FixedArray(decoder) | Shape::VariableArray(decoder), [i]) => {
                node.child(*i, count)?.value = Some(decoder.read(r)?);
                return Ok(());
            }
            (Shape::VariableArray(_) | Shape::VariableTable { .. }, []) => {
                let len = r.varint()?;
                // If the list got shorter, the old elements are gone.
                node.truncate(len.min(MAX_ARRAY as u64) as usize, count);
                node.value = Some(Value::U64(len));
                return Ok(());
            }
            (Shape::FixedTable { serializer, alternatives }, []) => {
                if r.bool()? {
                    let actual = if alternatives.is_empty() {
                        *serializer
                    } else {
                        // 0 is the declared type, 1 is the first alternative.
                        match r.ubitvar()? as usize {
                            0 => *serializer,
                            n => *alternatives
                                .get(n - 1)
                                .ok_or_else(|| bad("no such alternative type"))?,
                        }
                    };
                    if node.value != Some(Value::Table(actual)) {
                        node.truncate(0, count);
                        node.value = Some(Value::Table(actual));
                    }
                } else {
                    node.truncate(0, count);
                    node.value = None;
                }
                return Ok(());
            }
            (Shape::FixedTable { serializer: declared, .. }, _) => {
                serializer = match node.value {
                    Some(Value::Table(actual)) => actual,
                    _ => *declared,
                };
                path = rest;
            }
            (Shape::VariableTable { serializer: element }, [i, rest @ ..]) => {
                node = node.child(*i, count)?;
                serializer = *element;
                path = rest;
            }
            _ => return Err(bad("goes deeper than the field")),
        }
    }
}
