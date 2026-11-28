pub mod agents;
pub mod bsd;
pub mod containers;
pub mod cpu;
pub mod gpu;
pub mod kube;
pub mod mem;
pub mod net;
pub mod pci_ids;
pub mod sensors;
pub mod storage;
pub mod system;
pub mod tools;
pub mod zfs;

pub fn grew(cur: u64, prev: u64) -> u64 {
    match cur.checked_sub(prev) {
        Some(d) => d,
        None => Some(cur.wrapping_sub(prev)).filter(|d| *d <= u32::MAX as u64).unwrap_or(0),
    }
}
