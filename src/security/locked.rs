use anyhow::bail;
use zeroize::Zeroize as _;

pub struct LockedBytes {
    base: *mut u8,
    total: usize,
    page: usize,
    usable: usize,
    len: usize,
}

unsafe impl Send for LockedBytes {}
unsafe impl Sync for LockedBytes {}

impl LockedBytes {
    pub fn new(len: usize) -> anyhow::Result<Self> {
        let page = os::page_size();
        let usable = len.max(1).div_ceil(page) * page;
        let total = usable + 2 * page;
        let Some(base) = os::reserve(total) else {
            bail!("Couldn't allocate protected memory");
        };
        let data = unsafe { base.add(page) };
        if !os::open_up(data, usable) {
            os::release(base, total);
            bail!("Couldn't allocate protected memory");
        }
        os::pin(data, usable);
        Ok(Self {
            base,
            total,
            page,
            usable,
            len,
        })
    }

    fn data(&self) -> *mut u8 {
        unsafe { self.base.add(self.page) }
    }

    pub fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.data(), self.len) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.data(), self.len) }
    }
}

impl Drop for LockedBytes {
    fn drop(&mut self) {
        let data = self.data();
        unsafe { std::slice::from_raw_parts_mut(data, self.usable) }.zeroize();
        os::unpin(data, self.usable);
        os::release(self.base, self.total);
    }
}

#[cfg(unix)]
mod os {
    use std::ptr;

    pub fn page_size() -> usize {
        usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) })
            .ok()
            .filter(|&size| size > 0)
            .unwrap_or(4096)
    }

    pub fn reserve(len: usize) -> Option<*mut u8> {
        let base = unsafe {
            libc::mmap(
                ptr::null_mut(),
                len,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        (base != libc::MAP_FAILED).then_some(base.cast())
    }

    pub fn open_up(data: *mut u8, len: usize) -> bool {
        unsafe { libc::mprotect(data.cast(), len, libc::PROT_READ | libc::PROT_WRITE) == 0 }
    }

    pub fn pin(data: *mut u8, len: usize) {
        unsafe {
            libc::mlock(data.cast(), len);
            #[cfg(any(target_os = "linux", target_os = "android"))]
            {
                libc::madvise(data.cast(), len, libc::MADV_DONTDUMP);
                libc::madvise(data.cast(), len, libc::MADV_WIPEONFORK);
            }
            #[cfg(any(target_os = "freebsd", target_os = "openbsd"))]
            libc::madvise(data.cast(), len, libc::MADV_NOCORE);
        }
    }

    pub fn unpin(data: *mut u8, len: usize) {
        unsafe {
            libc::munlock(data.cast(), len);
        }
    }

    pub fn release(base: *mut u8, len: usize) {
        unsafe {
            libc::munmap(base.cast(), len);
        }
    }
}

#[cfg(windows)]
mod os {
    use std::ptr;
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_NOACCESS, PAGE_READWRITE, VirtualAlloc,
        VirtualFree, VirtualLock, VirtualProtect, VirtualUnlock,
    };
    use windows_sys::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};

    pub fn page_size() -> usize {
        let mut info: SYSTEM_INFO = unsafe { std::mem::zeroed() };
        unsafe { GetSystemInfo(&mut info) };
        usize::try_from(info.dwPageSize)
            .ok()
            .filter(|&size| size > 0)
            .unwrap_or(4096)
    }

    pub fn reserve(len: usize) -> Option<*mut u8> {
        let base =
            unsafe { VirtualAlloc(ptr::null(), len, MEM_RESERVE | MEM_COMMIT, PAGE_NOACCESS) };
        (!base.is_null()).then_some(base.cast())
    }

    pub fn open_up(data: *mut u8, len: usize) -> bool {
        let mut old = 0;
        unsafe { VirtualProtect(data.cast(), len, PAGE_READWRITE, &mut old) != 0 }
    }

    pub fn pin(data: *mut u8, len: usize) {
        unsafe {
            VirtualLock(data.cast(), len);
        }
    }

    pub fn unpin(data: *mut u8, len: usize) {
        unsafe {
            VirtualUnlock(data.cast(), len);
        }
    }

    pub fn release(base: *mut u8, _len: usize) {
        unsafe {
            VirtualFree(base.cast(), 0, MEM_RELEASE);
        }
    }
}

#[cfg(test)]
#[path = "../../tests/security/locked.rs"]
mod tests;
