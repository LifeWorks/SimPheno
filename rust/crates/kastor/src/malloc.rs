//! The global allocator of the `KaStor` binary (copied from crates/kasim/src/malloc.rs).
//!
//! The simulation allocates and frees small persistent-tree nodes at a high
//! rate (OCaml's minor heap); with glibc malloc that was ~30% of the run
//! time. mimalloc (v2) is used instead; no output depends on addresses.
//! Its default settings commit memory ahead (segments, arenas) and give it
//! back to the OS lazily, which costs 5-20 MB of peak RSS on small models
//! (more than OCaml): [`configure`] turns that off.

use std::os::raw::{c_int, c_long};

// links libmimalloc-sys (and its C library) into every binary of the crate
extern crate mimalloc as _;

extern "C" {
    // libmimalloc-sys (linked through the `mimalloc` crate)
    fn mi_option_set(option: c_int, value: c_long);
}

// `mi_option_t` values of mimalloc v2 (include/mimalloc.h)
const MI_OPTION_EAGER_COMMIT: c_int = 3;
const MI_OPTION_ARENA_EAGER_COMMIT: c_int = 4;
const MI_OPTION_PURGE_DELAY: c_int = 15;

/// Commit memory on demand only, give freed memory back at once. Run as an
/// ELF constructor ([`INIT`]), before the Rust runtime allocates anything
/// (options set later do not apply to the memory mimalloc already
/// reserved).
pub extern "C" fn configure() {
    // SAFETY: plain setters of mimalloc's option table, called before any
    // other thread exists
    unsafe {
        mi_option_set(MI_OPTION_EAGER_COMMIT, 0);
        mi_option_set(MI_OPTION_ARENA_EAGER_COMMIT, 0);
        mi_option_set(MI_OPTION_PURGE_DELAY, 0);
    }
}

/// `configure` in the platform's constructor table (each binary that links
/// this crate): `.init_array` (ELF), `__mod_init_func` (Mach-O), `.CRT$XCU`
/// (PE, run by the C runtime before `main`).
#[used]
#[cfg_attr(target_vendor = "apple", link_section = "__DATA,__mod_init_func")]
#[cfg_attr(windows, link_section = ".CRT$XCU")]
#[cfg_attr(not(any(target_vendor = "apple", windows)), link_section = ".init_array")]
pub static INIT: extern "C" fn() = configure;
