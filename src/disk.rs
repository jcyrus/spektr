//! Root device storage statistics (used, available, and total bytes).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskUsage {
    pub mount: String,
    pub total: u64,
    pub used: u64,
    pub available: u64,
}

impl DiskUsage {
    /// Percentage of user-allocatable capacity currently in use.
    /// Uses `used / (used + available)` to match `df`/`duf` even on filesystems
    /// that reserve blocks for root (e.g., ext4).
    pub fn used_percent(&self) -> f64 {
        let denom = self.used.saturating_add(self.available);
        if denom == 0 {
            0.0
        } else {
            (self.used as f64 / denom as f64 * 100.0).clamp(0.0, 100.0)
        }
    }

    /// Percentage of user-allocatable capacity that would be freed by deleting
    /// `reclaimable` bytes, capped at the currently used portion.
    pub fn reclaimable_percent(&self, reclaimable: u64) -> f64 {
        let denom = self.used.saturating_add(self.available);
        if denom == 0 {
            0.0
        } else {
            let capped = reclaimable.min(self.used);
            (capped as f64 / denom as f64 * 100.0).clamp(0.0, 100.0)
        }
    }
}

#[cfg(unix)]
pub fn root_usage() -> Option<DiskUsage> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    let mount = "/";
    let c_path = CString::new(Path::new(mount).as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let ret = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if ret != 0 {
        return None;
    }

    // Use `f_frsize` (fragment size) rather than `f_bsize`: on macOS APFS,
    // `f_bsize` reports the optimal I/O transfer size (1 MB) while block counts
    // are denominated in `f_frsize` (4 KB).
    #[allow(clippy::unnecessary_cast)]
    let (block_size, blocks, bfree, bavail) = {
        let frsize = stat.f_frsize as u64;
        let bsize = stat.f_bsize as u64;
        let unit = if frsize > 0 { frsize } else { bsize };
        (
            unit,
            stat.f_blocks as u64,
            stat.f_bfree as u64,
            stat.f_bavail as u64,
        )
    };

    let total = blocks.saturating_mul(block_size);
    if total == 0 {
        return None;
    }
    let free = bfree.saturating_mul(block_size);
    let available = bavail.saturating_mul(block_size);
    let used = total.saturating_sub(free);

    Some(DiskUsage {
        mount: mount.to_string(),
        total,
        used,
        available,
    })
}

#[cfg(windows)]
pub fn root_usage() -> Option<DiskUsage> {
    use std::env;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }

    let mut mount = env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
    if !mount.ends_with('\\') {
        mount.push('\\');
    }

    let wide: Vec<u16> = OsStr::new(&mount)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut avail = 0u64;
    let mut total = 0u64;
    let mut total_free = 0u64;

    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut total_free) };
    if ok == 0 || total == 0 {
        return None;
    }

    let used = total.saturating_sub(total_free);
    Some(DiskUsage {
        mount,
        total,
        used,
        available: avail,
    })
}

#[cfg(not(any(unix, windows)))]
pub fn root_usage() -> Option<DiskUsage> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_usage_returns_valid_device_stats() {
        let usage = root_usage().expect("root device usage should be readable");
        assert!(!usage.mount.is_empty());
        assert!(usage.total > 0);
        assert!(usage.used <= usage.total);
        assert!(usage.available <= usage.total);
        let pct = usage.used_percent();
        assert!((0.0..=100.0).contains(&pct), "unexpected percentage: {pct}");
    }

    #[test]
    fn percent_math_handles_zero_reserved_and_reclaimable_cap() {
        let empty = DiskUsage {
            mount: "/".to_string(),
            total: 0,
            used: 0,
            available: 0,
        };
        assert_eq!(empty.used_percent(), 0.0);
        assert_eq!(empty.reclaimable_percent(1_000), 0.0);

        let typical = DiskUsage {
            mount: "/".to_string(),
            total: 494_384_795_648,
            used: 452_195_995_648,
            available: 42_188_800_000,
        };
        assert!((typical.used_percent() - 91.466).abs() < 0.01);
        assert!((typical.reclaimable_percent(49_438_479_564) - 10.0).abs() < 0.01);

        // ext4-style root-reserved space where used + available < total
        let reserved = DiskUsage {
            mount: "/".to_string(),
            total: 1000,
            used: 760,
            available: 190,
        };
        assert!((reserved.used_percent() - 80.0).abs() < 0.001);

        // Reclaimable larger than used is capped at used_percent
        assert!((reserved.reclaimable_percent(9999) - reserved.used_percent()).abs() < 0.001);
    }
}
