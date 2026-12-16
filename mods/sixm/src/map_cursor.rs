//! Read the pause-map's own cursor hit, without creating a waypoint.
//! Xbox Series 1.0.2.1: map input update -> owner -> viewport -> cursor query.
use larp_mod_api::Vector3;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const SLOT: usize = 0x61bae88;
const UPDATE: usize = 0x2322ea0;
static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static PATCHED: AtomicUsize = AtomicUsize::new(0);
static SAMPLE: Mutex<Option<(Instant, usize, usize)>> = Mutex::new(None);
#[derive(Clone, Copy)]
struct Query {
    at: Instant,
    component: usize,
    viewport: usize,
    job: usize,
    screen: [f32; 2],
    stamp: Option<u32>,
}
static QUERY: Mutex<Option<Query>> = Mutex::new(None);
#[repr(C, align(16))]
struct Screen([f32; 4]);

fn screen(at: usize) -> Option<[f32; 2]> {
    let b = bytes::<8>(at)?;
    Some(std::array::from_fn(|i| f32::from_le_bytes(b[i*4..i*4+4].try_into().unwrap())))
}

fn bytes<const N: usize>(at: usize) -> Option<[u8; N]> {
    let mut b = [0; N];
    crate::pool::copy(at, &mut b).then_some(b)
}
fn ptr(at: usize) -> Option<usize> { usize::try_from(u64::from_le_bytes(bytes(at)?)).ok().filter(|v| *v >= 0x10000) }
fn point(status: u8, xyz: [f32; 3]) -> Option<Vector3> {
    (status == 1 && xyz.iter().all(|v| v.is_finite() && v.abs() < 100_000.0))
        .then(|| Vector3::new(xyz[0], xyz[1], xyz[2]))
}

fn original_or_vodka(base: usize) -> bool {
    let Some(head) = bytes::<12>(base + UPDATE) else { return false; };
    if head == [0x41,0x57,0x41,0x56,0x41,0x55,0x41,0x54,0x56,0x57,0x55,0x53] { return true; }
    // VODKA's mouse-map hook replaces the first eight bytes with a preserving
    // detour. Keep calling that entry, never its trampoline or an unhooked copy.
    if head[0] != 0xe9 || head[5..] != [0x90,0x90,0x90,0x56,0x57,0x55,0x53] { return false; }
    let relative = i32::from_le_bytes(head[1..5].try_into().unwrap());
    let Some(target) = (base + UPDATE + 5).checked_add_signed(relative as isize) else { return false; };
    bytes::<18>(target) == Some([0x9c,0x50,0x51,0x52,0x41,0x50,0x41,0x51,0x41,0x52,0x41,0x53,0x48,0x81,0xec,0x88,0,0])
        && bytes::<16>(base + UPDATE + 8) == Some([0x56,0x57,0x55,0x53,0x48,0x81,0xec,0x88,1,0,0,0xc5,0xf8,0x29,0xb4,0x24])
}

// The original virtual method uses RCX (the component), returns no meaningful
// value, and does not use incoming floating-point or stack parameters.
unsafe extern "system" fn observe(component: usize) {
    let original = ORIGINAL.load(Ordering::Acquire);
    if original == 0 { return; }
    // SAFETY: installed only over the verified virtual method with this ABI.
    let update: unsafe extern "system" fn(usize) = unsafe { std::mem::transmute(original) };
    unsafe { update(component); }
    let viewport = ptr(component + 0x30).and_then(|owner| ptr(owner + 0x10));
    if let Ok(mut sample) = SAMPLE.try_lock() { *sample = viewport.map(|p| (Instant::now(), component, p)); }
    // Queue the query on the title's map-update thread, rather than writing
    // cursor-query state from a Luau callback. Never set route/marker flags.
    if let Ok(mut pending) = QUERY.try_lock() {
        if let Some(q) = pending.as_mut().filter(|q| q.stamp.is_none() && q.component == component) {
            if q.at.elapsed() > Duration::from_secs(3) || viewport != Some(q.viewport)
                || ptr(q.viewport + 0x1c0) != Some(q.job)
                || bytes::<1>(component + 0xb0) != Some([0]) { *pending = None; return; }
            let Some(base) = crate::pool::title() else { return };
            let xy = Screen([q.screen[0], q.screen[1], 0., 0.]);
            // SAFETY: this exact title function is signature checked at install;
            // it accepts the live viewport query and an aligned screen vector.
            let request: unsafe extern "system" fn(usize, *const Screen) = unsafe { std::mem::transmute(base + 0x2a7dbd0) };
            unsafe { request(q.job, &xy); }
            q.stamp = bytes::<4>(q.job + 0x19a04).map(u32::from_le_bytes);
        }
    }
}

#[cfg(windows)]
unsafe fn replace(slot: usize, value: usize) -> bool {
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};
    let mut old = 0;
    // SAFETY: a verified, aligned vtable slot in the mapped title image.
    unsafe {
        if VirtualProtect(slot as *const _, 8, PAGE_READWRITE, &mut old) == 0 { return false; }
        (&*(slot as *const AtomicUsize)).store(value, Ordering::Release);
        let mut unused = 0;
        VirtualProtect(slot as *const _, 8, old, &mut unused);
    }
    true
}

pub(crate) fn install() {
    #[cfg(windows)]
    {
        static TRIED: OnceLock<()> = OnceLock::new();
        let Some(base) = crate::pool::title_if_there() else { return };
        TRIED.get_or_init(|| {
            // Actual map input call sites, cursor-result accessor and owner accessor.
            let guards: &[(usize, &[u8])] = &[
                (0x2325179, &[0x48,0x8b,0x49,0x30,0xe8,0x9e,0xee,0xff,0xff]),
                (0x2325187, &[0x48,0x8d,0x90,0xc0,1,0,0]),
                (0x530dc70, &[0x48,0x8b,0x41,0x10,0xc3]),
                (0x2a7dc70, &[0x48,0x83,0xc1,0x10,0xe9,7,0,0,0]),
                (0x2a7dc80, &[0x8a,0x81,0xf0,0x99,1,0,0x3c,1,0x75,0x0c]),
                (0x2a7dc8a, &[0xc5,0xf8,0x28,0x81,0x10,0x9a,1,0]),
                (0x232415d, &[0xc5,0xfb,0x10,0xb1,0x40,1,0,0]),
                (0x2324198, &[0xe8,0xf3,0x66,0xfb,0xff]),
                (0x2a7dbd0, &[0x48,0x83,0xec,0x38,0xc5,0xf8,0x28,2]),
                (0x2a7dbf6, &[0xc6,0x81,0xf0,0x99,1,0,0]),
                (0x2a7dc0d, &[0xc5,0xfb,0x10,2,0xc5,0xfb,0x11,0x81,0xfc,0x99,1,0]),
            ];
            if !guards.iter().all(|(rva, want)| {
                let mut got = [0; 16];
                crate::pool::copy(base + rva, &mut got[..want.len()]) && &got[..want.len()] == *want
            }) || !original_or_vodka(base) || ptr(base + SLOT) != Some(base + UPDATE) { return; }
            ORIGINAL.store(base + UPDATE, Ordering::Release);
            if unsafe { replace(base + SLOT, observe as *const () as usize) } {
                PATCHED.store(base + SLOT, Ordering::Release);
            }
        });
    }
}

pub(crate) fn request() -> Result<(), &'static str> {
    if !crate::map_visibility::map_open() { return Err("map_closed"); }
    if PATCHED.load(Ordering::Acquire) == 0 { return Err("unsupported_build"); }
    let (at, component, viewport) = (*SAMPLE.try_lock().map_err(|_| "busy")?).ok_or("no_map_update")?;
    if at.elapsed() > Duration::from_millis(250) { return Err("stale_map_update"); }
    if bytes::<1>(component + 0xb0) != Some([0]) { return Err("map_action_busy"); }
    let job = ptr(viewport + 0x1c0).ok_or("no_cursor_query")?;
    let xy = screen(component + 0x140).ok_or("no_screen_cursor")?;
    if !xy.iter().all(|v| v.is_finite() && *v >= 0. && *v <= 32768.) { return Err("invalid_screen_cursor"); }
    *QUERY.try_lock().map_err(|_| "busy")? = Some(Query {at: Instant::now(), component, viewport, job, screen: xy, stamp: None});
    Ok(())
}

pub(crate) fn coords() -> Result<Vector3, &'static str> {
    if !crate::map_visibility::map_open() { return Err("map_closed"); }
    let mut pending = QUERY.try_lock().map_err(|_| "busy")?;
    let q = (*pending).ok_or("no_cursor_request")?;
    if q.at.elapsed() > Duration::from_secs(3) { *pending = None; return Err("cursor_timeout"); }
    let Some(stamp) = q.stamp else { return Err("cursor_hit_pending"); };
    let job = q.job;
    if ptr(q.viewport + 0x1c0) != Some(job)
        || bytes::<4>(job + 0x19a04).map(u32::from_le_bytes) != Some(stamp)
        || screen(job + 0x19a0c) != Some(q.screen) { *pending = None; return Err("query_changed"); }
    let status = bytes::<1>(job + 0x19a00).ok_or("invalid_cursor_query")?[0];
    if status != 1 { return Err("cursor_hit_pending"); }
    let raw = bytes::<12>(job + 0x19a20).ok_or("invalid_cursor_position")?;
    let xyz = std::array::from_fn(|i| f32::from_le_bytes(raw[i*4..i*4+4].try_into().unwrap()));
    let result = point(status, xyz).ok_or("cursor_hit_pending");
    // A replacement query or a completed page transition invalidates this read.
    if ptr(q.viewport + 0x1c0) != Some(job) || bytes::<1>(job + 0x19a00).map(|v|v[0]) != Some(status)
        || bytes::<4>(job + 0x19a04).map(u32::from_le_bytes) != Some(stamp)
        || screen(job + 0x19a0c) != Some(q.screen) { return Err("query_changed"); }
    *pending = None;
    result
}

pub(crate) fn uninstall() {
    #[cfg(windows)]
    {
        let slot = PATCHED.swap(0, Ordering::AcqRel);
        if slot != 0 && ptr(slot) == Some(observe as *const () as usize) {
            unsafe { replace(slot, ORIGINAL.load(Ordering::Acquire)); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slop_map_cursor_requires_a_ready_finite_bounded_hit() {
        assert!(point(1, [12., -34., 0.]).is_some());
        for state in [0,2,255] { assert!(point(state, [12.,34.,0.]).is_none()); }
        for value in [f32::NAN,f32::INFINITY,100000.,-100000.] {
            for axis in 0..3 { let mut xyz=[0.;3]; xyz[axis]=value; assert!(point(1,xyz).is_none()); }
        }
    }
}
