//! The Mac's memory, and when a model is too large for it.
//!
//! "Too large" is a warning in Settings, never a block (PRD 07). One rule
//! covers both sources: a model is too large when what it needs is more than
//! [`MEMORY_SHARE_PERCENT`] of the Mac's memory. For an entry of Mneme's list
//! "what it needs" is the peak memory issue 037 measured for it
//! (`NotesModelSpec::memory_bytes`); for a file the user picked it is the
//! file's size, the only number known without loading it.
//!
//! The rest is left for macOS, the app and Whisper's warm model (up to
//! 1.6 GB). With this rule Qwen3.5 4B (4.86 GB) is not too large on an 8 GB
//! Mac, whose limit is 5.15 GB.

/// The share of the Mac's memory a model may need before it is flagged.
pub const MEMORY_SHARE_PERCENT: u64 = 60;

/// The Mac's physical memory in bytes (`hw.memsize`), or `None` if it cannot
/// be read.
#[cfg(target_os = "macos")]
pub fn mac_memory_bytes() -> Option<u64> {
    let mut value: u64 = 0;
    let mut size = std::mem::size_of::<u64>();
    // SAFETY: the name is a NUL-terminated C string, `value` is a writable
    // u64 and `size` holds its size, which is what `hw.memsize` returns; no
    // new value is set (null pointer, length 0).
    let status = unsafe {
        libc::sysctlbyname(
            c"hw.memsize".as_ptr(),
            (&raw mut value).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (status == 0 && size == std::mem::size_of::<u64>() && value > 0).then_some(value)
}

/// The computer's physical memory in bytes, or `None` if it cannot be read.
#[cfg(not(target_os = "macos"))]
pub fn mac_memory_bytes() -> Option<u64> {
    // SAFETY: sysconf only reads its argument; it returns -1 on failure.
    let (pages, size) = unsafe {
        (
            libc::sysconf(libc::_SC_PHYS_PAGES),
            libc::sysconf(libc::_SC_PAGESIZE),
        )
    };
    let bytes = u64::try_from(pages)
        .ok()?
        .checked_mul(u64::try_from(size).ok()?)?;
    (bytes > 0).then_some(bytes)
}

/// True when a model that needs `required_bytes` is too large for a Mac with
/// `mac_memory_bytes` of memory: more than [`MEMORY_SHARE_PERCENT`] of it.
/// Exactly at the limit is not too large.
pub fn too_large(required_bytes: u64, mac_memory_bytes: u64) -> bool {
    u128::from(required_bytes) * 100
        > u128::from(mac_memory_bytes) * u128::from(MEMORY_SHARE_PERCENT)
}

/// [`too_large`] against this Mac's memory. False when the memory cannot be
/// read: the flag is only a warning, so an unknown stays quiet.
pub fn too_large_for_this_mac(required_bytes: u64) -> bool {
    mac_memory_bytes().is_some_and(|memory| too_large(required_bytes, memory))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn the_flag_turns_on_one_byte_past_sixty_percent() {
        // 60% of 10,000 bytes is 6,000.
        assert!(!too_large(5_999, 10_000));
        assert!(!too_large(6_000, 10_000));
        assert!(too_large(6_001, 10_000));
        // On a real size: 60% of 8 GiB is 5,153,960,755.2 bytes.
        let limit = 8 * GIB * 60 / 100;
        assert_eq!(limit, 5_153_960_755);
        assert!(!too_large(limit, 8 * GIB));
        assert!(too_large(limit + 1, 8 * GIB));
    }

    #[test]
    fn the_small_model_fits_an_8_gb_mac_and_a_large_one_does_not() {
        // Qwen3.5 4B's measured peak (issue 037).
        assert!(!too_large(4_860_000_000, 8 * GIB));
        // A large-tier model (10–12 GB, PRD 07) on a 16 GB Mac.
        assert!(too_large(11_000_000_000, 16 * GIB));
        assert!(!too_large(11_000_000_000, 32 * GIB));
    }

    #[test]
    fn huge_values_do_not_overflow() {
        assert!(!too_large(u64::MAX / 2, u64::MAX));
        assert!(too_large(u64::MAX, u64::MAX));
        assert!(too_large(1, 0));
        assert!(!too_large(0, 0));
    }

    #[test]
    fn this_mac_reports_its_memory() {
        let memory = mac_memory_bytes().expect("hw.memsize is readable");
        // Every Mac Mneme supports has at least 8 GB.
        assert!(memory >= 8 * GIB, "{memory}");
        assert_eq!(memory % (1024 * 1024), 0, "{memory} is whole megabytes");
        assert!(!too_large_for_this_mac(0));
        assert!(too_large_for_this_mac(memory));
    }
}
