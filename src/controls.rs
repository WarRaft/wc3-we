//! What the system's controls remember: a combo box's and a list's items,
//! a button's check, a tree's and a tab's items. World Editor fills them
//! and reads its choices back from them.

use std::collections::HashMap;
use std::sync::Mutex;

use wc3_run::win::{cstr, put_cstr, window};

#[derive(Default)]
struct Control {
    items: Vec<(String, u32)>,
    selected: i32,
    check: u32,
    limits: (i32, i32, i32),
}

static CONTROLS: Mutex<Option<HashMap<u32, Control>>> = Mutex::new(None);

/// A list's operation, whichever its control.
enum Op {
    Add,
    Insert,
    Delete,
    Reset,
    Count,
    Select,
    Selected,
    Text,
    TextLen,
    Find,
    Data,
    SetData,
}

/// The message as a list's operation: `CB_*` and `LB_*`.
fn op(class: &str, msg: u32) -> Option<Op> {
    use Op::*;
    Some(match (class, msg) {
        ("combobox", 0x143) | ("listbox", 0x180) => Add,
        ("combobox", 0x14A) | ("listbox", 0x181) => Insert,
        ("combobox", 0x144) | ("listbox", 0x182) => Delete,
        ("combobox", 0x14B) | ("listbox", 0x184) => Reset,
        ("combobox", 0x146) | ("listbox", 0x18B) => Count,
        ("combobox", 0x14E) | ("listbox", 0x186) => Select,
        ("combobox", 0x147) | ("listbox", 0x188) => Selected,
        ("combobox", 0x148) | ("listbox", 0x189) => Text,
        ("combobox", 0x149) | ("listbox", 0x18A) => TextLen,
        ("combobox", 0x14C | 0x158) | ("listbox", 0x18F | 0x1A2) => Find,
        ("combobox", 0x150) | ("listbox", 0x199) => Data,
        ("combobox", 0x151) | ("listbox", 0x19A) => SetData,
        _ => return None,
    })
}

/// What a control of the system's answers; none: the default procedure's.
pub fn message(h: u32, msg: u32, w: u32, l: u32) -> Option<u64> {
    let class = window::window(h)?.class;
    let mut g = CONTROLS.lock().unwrap();
    let all = g.get_or_insert_default();
    if msg == 0x82 {
        all.remove(&h);
        return None;
    }
    let c = all.entry(h).or_insert_with(|| Control { selected: -1, limits: (0, 100, 0), ..Default::default() });
    const ERR: u64 = u32::MAX as u64;
    if let Some(o) = op(&class, msg) {
        let at = w as usize;
        return Some(match o {
            Op::Add => {
                c.items.push((if l < 0x1_0000 { String::new() } else { cstr(l) }, 0));
                c.items.len() as u64 - 1
            }
            Op::Insert => {
                let at = if w == u32::MAX { c.items.len() } else { at.min(c.items.len()) };
                c.items.insert(at, (if l < 0x1_0000 { String::new() } else { cstr(l) }, 0));
                at as u64
            }
            Op::Delete if at < c.items.len() => {
                c.items.remove(at);
                c.items.len() as u64
            }
            Op::Reset => {
                c.items.clear();
                c.selected = -1;
                0
            }
            Op::Count => c.items.len() as u64,
            Op::Select => {
                c.selected = if at < c.items.len() { w as i32 } else { -1 };
                c.selected as u32 as u64
            }
            Op::Selected => c.selected as u32 as u64,
            Op::Text if at < c.items.len() => put_cstr(l, 260, &c.items[at].0) as u64,
            Op::TextLen if at < c.items.len() => c.items[at].0.len() as u64,
            Op::Find => {
                let t = cstr(l).to_lowercase();
                c.items.iter().position(|i| i.0.to_lowercase().starts_with(&t)).map(|i| i as u64).unwrap_or(ERR)
            }
            Op::Data if at < c.items.len() => c.items[at].1 as u64,
            Op::SetData if at < c.items.len() => {
                c.items[at].1 = l;
                0
            }
            _ => ERR,
        });
    }
    Some(match (class.as_str(), msg) {
        ("button", 0xF0) => c.check as u64,
        ("button", 0xF1) => {
            c.check = w;
            0
        }
        // Trackbars: the place, the least, the most; set so.
        ("msctls_trackbar32", 0x400) => c.limits.2 as u32 as u64,
        ("msctls_trackbar32", 0x401) => c.limits.0 as u32 as u64,
        ("msctls_trackbar32", 0x402) => c.limits.1 as u32 as u64,
        ("msctls_trackbar32", 0x405) => {
            c.limits.2 = l as i32;
            0
        }
        // TVM_INSERTITEM: an item's handle; LVM_INSERTITEM, TCM_INSERTITEM
        // and how many there are.
        ("systreeview32", 0x1100) => {
            c.items.push((String::new(), 0));
            c.items.len() as u64 * 4 + 0x30_0000
        }
        ("systreeview32", 0x1105) | ("syslistview32", 0x1004) | ("systabcontrol32", 0x1304) => c.items.len() as u64,
        ("syslistview32", 0x1007) | ("systabcontrol32", 0x1307) => {
            c.items.push((String::new(), 0));
            if c.selected < 0 && class == "systabcontrol32" {
                c.selected = 0;
            }
            c.items.len() as u64 - 1
        }
        ("syslistview32", 0x1009) | ("systabcontrol32", 0x1309) => {
            c.items.clear();
            c.selected = -1;
            1
        }
        ("syslistview32", 0x100C) => ERR,
        ("systabcontrol32", 0x130B) => c.selected as u32 as u64,
        ("systabcontrol32", 0x130C) => std::mem::replace(&mut c.selected, w as i32) as u32 as u64,
        _ => return None,
    })
}
