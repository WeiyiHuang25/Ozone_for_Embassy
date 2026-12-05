use crate::dwarf::{Id, Index, Node};
use gimli as g;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct Header {
    size: u64,
    executor: u64,
    poll: u64,
    spawn: u64,
    queue: u64,
    bits: bool,
    next: i64,
}
pub fn header(ix: &Index, id: Id) -> Option<Header> {
    let size = ix.nodes.get(&id)?.size.filter(|v| (1..=512).contains(v))?;
    let member = |base, key| {
        let m = ix.field(base, key)?;
        Some((m.offset?, ix.ty(m)?.size?))
    };
    let (executor, 4) = member(id, "executor")? else {
        return None;
    };
    let (poll, 4) = member(id, "poll_fn")? else {
        return None;
    };
    let state = ix.field(id, "state")?;
    let st = state.ty?;
    let (s, q, w, bits) = match (member(st, "spawned"), member(st, "run_queued")) {
        (Some((s, 1)), Some((q, 1))) => (s, q, 1, false),
        (None, None) => {
            let (s, w @ (1 | 4)) = member(st, "state")? else {
                return None;
            };
            (s, s, w, true)
        }
        _ => return None,
    };
    let spawn = state.offset?.checked_add(s)?;
    let queue = state.offset?.checked_add(q)?;
    let next = member(id, "all_tasks_next")
        .and_then(|(n, w)| (w == 4 && n.checked_add(w)? <= size).then_some(n));
    let mut ranges = vec![(executor, 4), (poll, 4), (spawn, w)];
    if !bits {
        ranges.push((queue, 1));
    }
    if let Some(n) = next {
        ranges.push((n, 4));
    }
    ranges.sort();
    let mut end = 0;
    for (s, w) in ranges {
        if s < end {
            return None;
        }
        end = s.checked_add(w)?;
        if end > size {
            return None;
        }
    }
    Some(Header {
        size,
        executor,
        poll,
        spawn,
        queue,
        bits,
        next: next.map_or(-1, |n| n as i64),
    })
}

#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct AwaitMap {
    function: String,
    offset: u64,
    width: u64,
    sites: BTreeMap<u64, String>,
    pub complete: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    children: BTreeMap<u64, Vec<Branch>>,
}
#[derive(Default, Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct Branch {
    label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    signal: Option<SignalRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    map: Option<AwaitMap>,
    #[serde(skip_serializing_if = "Option::is_none")]
    guard: Option<Guard>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    branches: Vec<Branch>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    incomplete: bool,
}
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct SignalRef {
    offset: u64,
    width: u64,
    alignment: u64,
}
#[derive(Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct Guard {
    offset: u64,
    width: u64,
    future: Option<u64>,
    inactive: Vec<u64>,
    default_inactive: bool,
}

// Each embedded field must fit inside its immediate parent. All output offsets are
// relative to the task slot. Pointer fields never become target-memory traversal roots.
fn embedded(ix: &Index, owner: Id, member: &Node, base: u64) -> Option<(Id, u64)> {
    let size = ix.nodes.get(&owner)?.size?;
    let pos = member.offset?;
    if pos.checked_add(ix.ty(member)?.size?)? > size {
        return None;
    }
    Some((member.ty?, base.checked_add(pos)?))
}
fn tag(ix: &Index, id: Id, base: u64) -> Option<(Id, u64, u64)> {
    let (part, n) = ix.children(id, g::DW_TAG_variant_part).next()?;
    let m = ix.nodes.get(&n.discr?)?;
    let (_, off) = embedded(ix, id, m, base)?;
    let width = ix.ty(m)?.size?;
    matches!(width, 1 | 2 | 4).then_some((part, off, width))
}
fn state_map(ix: &Index, id: Id, base: u64, depth: usize, budget: &mut usize) -> Option<AwaitMap> {
    let (part, offset, width) = tag(ix, id, base)?;
    let function = ix.nodes.get(&id)?.full.rsplit_once("::")?.0.to_owned();
    let mut map = AwaitMap {
        function,
        offset,
        width,
        sites: BTreeMap::new(),
        children: BTreeMap::new(),
        complete: true,
    };
    for (variant, v) in ix.children(part, g::DW_TAG_variant) {
        let Some((_, m)) = ix.children(variant, g::DW_TAG_member).next() else {
            map.complete = false;
            continue;
        };
        let Some((value, kind)) = v.value.zip(ix.ty(m)) else {
            map.complete = false;
            continue;
        };
        if matches!(kind.name.as_str(), "Unresumed" | "Returned" | "Panicked") {
            map.sites.insert(value, "No saved await".into());
            continue;
        }
        if !kind.name.starts_with("Suspend") {
            map.complete = false;
            continue;
        }
        if let Some(line) = &m.line {
            map.sites.insert(value, line.clone());
        } else {
            map.complete = false;
        }
        let child = embedded(ix, id, m, base).and_then(|(ty, start)| {
            let awaited = ix.field(ty, "__awaitee")?;
            embedded(ix, ty, awaited, start)
        });
        let branch = match child {
            Some((child, at)) => describe(ix, child, at, depth + 1, budget),
            None => Some(Branch {
                incomplete: true,
                ..Default::default()
            }),
        };
        if let Some(b) = branch {
            map.complete &= b.complete();
            map.children.insert(value, vec![b]);
        }
    }
    map.complete &= !map.sites.is_empty();
    Some(map)
}
impl Branch {
    fn complete(&self) -> bool {
        !self.incomplete
            && self.map.as_ref().is_none_or(|m| m.complete)
            && self.branches.iter().all(Branch::complete)
    }
}
fn join_payload(ix: &Index, id: Id, base: u64) -> Option<(Guard, Id, u64)> {
    let (part, offset, width) = tag(ix, id, base)?;
    let mut future = None;
    let mut inactive = Vec::new();
    let mut default_seen = false;
    let mut future_value = None;
    for (variant, v) in ix.children(part, g::DW_TAG_variant) {
        // A discriminant range is not a default variant.
        if v.has_discr_list {
            return None;
        }
        if v.value.is_none() {
            if default_seen {
                return None;
            }
            default_seen = true;
        }
        let (_, m) = ix.children(variant, g::DW_TAG_member).next()?;
        let (ty, start) = embedded(ix, id, m, base)?;
        match ix.nodes.get(&ty)?.name.as_str() {
            "Future" if future.is_none() => {
                future_value = v.value;
                future = Some(embedded(ix, ty, ix.field(ty, "__0")?, start)?);
            }
            "Done" | "Gone" => {
                if let Some(val) = v.value {
                    inactive.push(val);
                }
            }
            _ => return None,
        }
    }
    let (f, at) = future?;
    Some((
        Guard {
            offset,
            width,
            future: future_value,
            inactive,
            default_inactive: default_seen && future_value.is_some(),
        },
        f,
        at,
    ))
}
fn signal_receiver(ix: &Index, poll_fn: Id, base: u64) -> Option<SignalRef> {
    let (closure, start) = embedded(ix, poll_fn, ix.field(poll_fn, "f")?, base)?;
    let path = ix
        .nodes
        .get(&closure)?
        .full
        .strip_prefix("embassy_sync::signal::")?;
    let (implementation, closure_name) = path.split_once("::wait::")?;
    implementation
        .strip_prefix("{impl#")?
        .strip_suffix('}')?
        .parse::<u32>()
        .ok()?;
    if !closure_name.starts_with("{closure_env#") {
        return None;
    }
    let (reference, offset) = embedded(ix, closure, ix.field(closure, "self")?, start)?;
    let pointer = ix.nodes.get(&reference)?;
    let signal = ix.ty(pointer)?;
    if pointer.tag != g::DW_TAG_pointer_type
        || pointer.size != Some(4)
        || signal.tag != g::DW_TAG_structure_type
        || !signal.full.starts_with("embassy_sync::signal::Signal<")
        || pointer.name.strip_prefix('&') != Some(signal.full.as_str())
    {
        return None;
    }
    let alignment = signal.alignment.unwrap_or(1);
    alignment.is_power_of_two().then_some(SignalRef {
        offset,
        width: 4,
        alignment,
    })
}

fn describe(ix: &Index, id: Id, base: u64, depth: usize, budget: &mut usize) -> Option<Branch> {
    let n = ix.nodes.get(&id)?;
    let mut b = Branch::default();
    if depth > 16 || *budget == 0 {
        b.incomplete = true;
        return Some(b);
    }
    *budget -= 1;
    if n.name.starts_with("{async_fn_env")
        || n.name.starts_with("{async_block_env")
        || ix.children(id, g::DW_TAG_variant_part).any(|(part, _)| {
            ix.children(part, g::DW_TAG_variant).any(|(v, _)| {
                ix.children(v, g::DW_TAG_member)
                    .any(|(_, m)| ix.ty(m).is_some_and(|t| t.name == "Unresumed"))
            })
        })
    {
        b.map = state_map(ix, id, base, depth, budget);
        b.incomplete = b.map.is_none();
        return Some(b);
    }
    let family = n.full.split('<').next()?;
    let (join, count) = match family {
        "core::future::poll_fn::PollFn" => {
            b.signal = Some(signal_receiver(ix, id, base)?);
            return Some(b);
        }
        "embassy_futures::select::Select" => (false, 2),
        "embassy_futures::select::Select3" => (false, 3),
        "embassy_futures::select::Select4" => (false, 4),
        "embassy_futures::select::Select5" => (false, 5),
        "embassy_futures::join::Join" => (true, 2),
        "embassy_futures::join::Join3" => (true, 3),
        "embassy_futures::join::Join4" => (true, 4),
        "embassy_futures::join::Join5" => (true, 5),
        _ => return None, // A handwritten poll implementation has no compiler suspension line.
    };
    for k in 0..count {
        let key = if join {
            format!("Fut{}", k + 1)
        } else {
            char::from(b'a' + k).to_string()
        };
        let child = ix
            .field(id, &key)
            .and_then(|m| embedded(ix, id, m, base))
            .and_then(|(ty, at)| {
                let (guard, ty, at) = if join {
                    let (g, f, pos) = join_payload(ix, ty, at)?;
                    (Some(g), f, pos)
                } else {
                    (None, ty, at)
                };
                let mut result = describe(ix, ty, at, depth + 1, budget).unwrap_or_default();
                result.guard = guard;
                Some(result)
            });
        let mut child = child.unwrap_or_else(|| Branch {
            incomplete: true,
            ..Default::default()
        });
        child.label = format!("{} {}", if join { "join" } else { "select" }, k + 1);
        b.branches.push(child);
    }
    Some(b)
}
#[derive(Serialize)]
pub struct Pool {
    pub name: String,
    pub address: u64,
    stride: u64,
    count: u64,
    symbol: String,
    #[serde(rename = "awaitMap")]
    pub map: Option<AwaitMap>,
}
pub fn pool(ix: &Index, id: Id, symbol: Option<(u64, u64)>, ram: &[(u64, u64)]) -> Option<Pool> {
    let var = ix.nodes.get(&id)?;
    let (task_path, _) = var.full.rsplit_once("::")?;
    let (scope, name) = task_path.rsplit_once("::")?;
    let holder = ix.ty(var)?;
    let size = holder.size.filter(|s| *s > 0)?;
    let addr = symbol.map(|s| s.0).or(var.address)?;
    if var.address.is_some_and(|a| a != addr)
        || symbol.is_some_and(|(_, s)| s != 0 && s != size)
        || addr == 0
        || addr % 4 != 0
        || !ram
            .iter()
            .any(|(lo, hi)| *lo <= addr && addr.checked_add(size).is_some_and(|e| e <= *hi))
    {
        return None;
    }
    let mut layouts = BTreeSet::new();
    let mut maps = BTreeSet::new();
    for &s in ix.storage.get(&format!(
        "{scope}::__{name}_task::__{name}_task_inner_function"
    ))? {
        let shape = (|| {
            let stride = ix
                .nodes
                .get(&s)?
                .size
                .filter(|s| *s > 0 && *s % 4 == 0 && size % s == 0)?;
            let raw = ix.field(s, "raw")?;
            let payload = ix.field(s, "future")?;
            let header = ix.ty(raw)?;
            let (wrapper, offset) = embedded(ix, s, payload, 0)?;
            let (_, f) = ix
                .children(s, g::DW_TAG_template_type_parameter)
                .find(|(_, p)| p.name == "F")?;
            if raw.offset != Some(0)
                || header.full != "embassy_executor::raw::TaskHeader"
                || header.size? > offset
                || ix.ty(f)?.size? != ix.nodes.get(&wrapper)?.size?
            {
                return None;
            }
            Some((stride, offset, f.ty?))
        })();
        if let Some((stride, offset, f)) = shape {
            layouts.insert((stride, offset));
            if let Some(m) = state_map(ix, f, offset, 0, &mut 1024) {
                maps.insert(m);
            }
        }
    }
    if layouts.len() != 1 {
        return None;
    }
    let (stride, _) = layouts.pop_first()?;
    Some(Pool {
        name: task_path.to_owned(),
        address: addr,
        stride,
        count: size / stride,
        symbol: if symbol.is_some() {
            var.symbol.clone()
        } else {
            String::new()
        },
        map: if maps.len() == 1 {
            maps.pop_first()
        } else {
            None
        },
    })
}
