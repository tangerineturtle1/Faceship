//! The upscaler kits' own programs (AMD's FidelityFX SDK, Intel's XeSS SDK), loaded from the
//! kits folder where `sb4 build` fetched them (`hd/kits/<kit>/`, checked against their pins
//! there; see `tools/hd-pack/src/kits.rs`). Nothing of them is in the repository: their
//! functions and structures are declared here as their headers lay them out, and a kit that is
//! not there is simply not offered.
//!
//! The kits are Windows programs, but for DLSS on Linux (x86-64), whose kit there is DLSS's
//! Linux programs: they are run by the NVIDIA driver's NGX (`dlss_ngx.rs`), in place of
//! Streamline (`dlss.rs`), with the same API.

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
pub(crate) mod dlss;
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[path = "dlss_ngx.rs"]
pub(crate) mod dlss;
pub(crate) mod ffx;
pub(crate) mod xess;

use std::ffi::CStr;
use std::path::{Path, PathBuf};

use sb4_settings::Upscaler;

/// A kit's program under `kits`, if the kit was fetched whole and has it, and runs here: the
/// kits are Windows programs, but for DLSS's on Linux ([`sb4_hd::kit_runs_here`]).
fn kit_program(kits: &Path, upscaler: Upscaler, program: &str) -> Option<PathBuf> {
    let id = upscaler.kit()?;
    if !sb4_hd::kit_runs_here(id) {
        return None;
    }
    let path = kits.join(id).join(program);
    (sb4_hd::kit_fetched(kits, id) && path.is_file()).then_some(path)
}

/// The FidelityFX SDK's loader, where it was fetched.
pub(crate) fn fsr_program(kits: &Path) -> Option<PathBuf> {
    kit_program(kits, Upscaler::Fsr, ffx::LOADER)
}

/// XeSS's program, where it was fetched.
pub(crate) fn xess_program(kits: &Path) -> Option<PathBuf> {
    kit_program(kits, Upscaler::Xess, xess::PROGRAM)
}

/// Streamline's program (DLSS's way in), or on Linux DLSS's own, where it was fetched.
pub(crate) fn dlss_program(kits: &Path) -> Option<PathBuf> {
    kit_program(kits, Upscaler::Dlss, dlss::PROGRAM)
}

/// The FidelityFX loader, where FSR 3 frame generation's program was fetched beside it (the
/// loader finds it there).
pub(crate) fn fsr_frame_generation(kits: &Path) -> Option<PathBuf> {
    fsr_program(kits).filter(|_| sb4_hd::frame_generation_fetched(kits, "fsr"))
}

/// The frame generation on offer with the kits in `kits`: those fetched with their frame
/// generation. Off always.
pub fn frame_generation_offered(kits: Option<&Path>) -> Vec<sb4_settings::FrameGeneration> {
    let mut offered = vec![sb4_settings::FrameGeneration::Off];
    if kits.and_then(fsr_frame_generation).is_some() {
        offered.push(sb4_settings::FrameGeneration::Fsr);
    }
    // DLSS's, a Streamline plugin beside the DLSS upscaler's.
    if kits.is_some_and(|k| dlss_program(k).is_some() && sb4_hd::frame_generation_fetched(k, "dlss")) {
        offered.push(sb4_settings::FrameGeneration::Dlss);
    }
    offered
}

/// The upscalers on offer with the kits in `kits`: those fetched. Off always.
pub fn offered(kits: Option<&Path>) -> Vec<Upscaler> {
    let mut offered = vec![Upscaler::Off];
    if let Some(kits) = kits {
        if fsr_program(kits).is_some() {
            offered.push(Upscaler::Fsr);
        }
        if xess_program(kits).is_some() {
            offered.push(Upscaler::Xess);
        }
        if dlss_program(kits).is_some() {
            offered.push(Upscaler::Dlss);
        }
    }
    offered
}

/// A loaded program, let go when dropped.
pub(crate) struct Library {
    /// The module's handle (an `HMODULE`), as a number so that the renderer can move between
    /// threads.
    #[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
    handle: usize,
    pub path: PathBuf,
}

impl Library {
    /// Loads the program at `path`; what it loads in turn is looked for beside it first.
    #[cfg(windows)]
    pub(crate) fn open(path: &Path) -> Result<Library, String> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::System::LibraryLoader::{LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let handle = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        if handle.is_null() {
            return Err(format!("{} could not be loaded ({})", path.display(), std::io::Error::last_os_error()));
        }
        Ok(Library { handle: handle as usize, path: path.to_path_buf() })
    }

    /// (On Linux: a bare name is looked for as the system's loader looks for libraries.)
    #[cfg(target_os = "linux")]
    pub(crate) fn open(path: &Path) -> Result<Library, String> {
        use std::os::unix::ffi::OsStrExt;
        let name = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|_| format!("{}: a zero in its name", path.display()))?;
        let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() {
            let error = unsafe { libc::dlerror() };
            let why = if error.is_null() { "no reason given".into() } else { unsafe { CStr::from_ptr(error) }.to_string_lossy().into_owned() };
            return Err(format!("{} could not be loaded ({why})", path.display()));
        }
        Ok(Library { handle: handle as usize, path: path.to_path_buf() })
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    pub(crate) fn open(path: &Path) -> Result<Library, String> {
        Err(format!("{}: the kits are loaded on Windows only", path.display()))
    }

    /// The function `name`, as type `F` (a function pointer of the program's own signature).
    ///
    /// # Safety
    /// `F` must be the function's true type.
    #[cfg(windows)]
    pub(crate) unsafe fn function<F: Copy>(&self, name: &CStr) -> Result<F, String> {
        use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
        assert_eq!(size_of::<F>(), size_of::<usize>(), "a function pointer");
        let found = unsafe { GetProcAddress(self.handle as _, name.as_ptr() as *const u8) };
        match found {
            Some(f) => Ok(unsafe { std::mem::transmute_copy::<unsafe extern "system" fn() -> isize, F>(&f) }),
            None => Err(format!("{} has no function {}", self.path.display(), name.to_string_lossy())),
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) unsafe fn function<F: Copy>(&self, name: &CStr) -> Result<F, String> {
        assert_eq!(size_of::<F>(), size_of::<usize>(), "a function pointer");
        let found = unsafe { libc::dlsym(self.handle as *mut libc::c_void, name.as_ptr()) };
        if found.is_null() {
            return Err(format!("{} has no function {}", self.path.display(), name.to_string_lossy()));
        }
        Ok(unsafe { std::mem::transmute_copy::<*mut libc::c_void, F>(&found) })
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    pub(crate) unsafe fn function<F: Copy>(&self, name: &CStr) -> Result<F, String> {
        Err(format!("{} has no function {}", self.path.display(), name.to_string_lossy()))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            windows_sys::Win32::Foundation::FreeLibrary(self.handle as _);
        }
        #[cfg(target_os = "linux")]
        unsafe {
            libc::dlclose(self.handle as *mut libc::c_void);
        }
    }
}

/// UTF-16 text from a kit (FidelityFX's messages), up to its terminating zero.
pub(crate) fn wide_text(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    let mut n = 0;
    // Bounded, should a message not end.
    while n < 4096 && unsafe { *text.add(n) } != 0 {
        n += 1;
    }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, n) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (macOS and Linux: the kits are Windows programs, so none is offered there, even one that
    /// is there whole; see `kit_program`. DLSS's is offered on Linux, without frame generation.)
    #[test]
    #[cfg(not(windows))]
    fn no_kit_but_dlss_is_offered_off_windows() {
        let kits = std::env::temp_dir().join(format!("sb4-render-kits-elsewhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&kits);
        std::fs::create_dir_all(kits.join("fsr")).unwrap();
        std::fs::write(kits.join("fsr").join(ffx::LOADER), b"").unwrap();
        std::fs::write(kits.join("fsr").join(sb4_hd::KIT_STAMP), b"").unwrap();
        std::fs::write(kits.join("fsr").join(sb4_hd::frame_generation_program("fsr").unwrap()), b"").unwrap();
        assert_eq!(offered(Some(&kits)), vec![sb4_settings::Upscaler::Off]);
        assert_eq!(frame_generation_offered(Some(&kits)), vec![sb4_settings::FrameGeneration::Off]);
        std::fs::create_dir_all(kits.join("dlss")).unwrap();
        std::fs::write(kits.join("dlss").join(sb4_hd::KIT_STAMP), b"").unwrap();
        std::fs::write(kits.join("dlss").join(dlss::PROGRAM), b"").unwrap();
        let dlss_here = cfg!(all(target_os = "linux", target_arch = "x86_64"));
        assert_eq!(offered(Some(&kits)).contains(&sb4_settings::Upscaler::Dlss), dlss_here);
        assert_eq!(frame_generation_offered(Some(&kits)), vec![sb4_settings::FrameGeneration::Off]);
        let _ = std::fs::remove_dir_all(&kits);
    }

    #[test]
    #[cfg(windows)]
    fn a_kit_is_offered_only_when_fetched_whole() {
        let kits = std::env::temp_dir().join(format!("sb4-render-kits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&kits);
        assert_eq!(offered(None), vec![sb4_settings::Upscaler::Off]);
        assert_eq!(offered(Some(&kits)), vec![sb4_settings::Upscaler::Off]);
        std::fs::create_dir_all(kits.join("fsr")).unwrap();
        std::fs::write(kits.join("fsr").join(ffx::LOADER), b"").unwrap();
        // Not finished: no stamp.
        assert_eq!(offered(Some(&kits)), vec![sb4_settings::Upscaler::Off]);
        std::fs::write(kits.join("fsr").join(sb4_hd::KIT_STAMP), b"").unwrap();
        assert_eq!(offered(Some(&kits)), vec![sb4_settings::Upscaler::Off, sb4_settings::Upscaler::Fsr]);
        // FSR's frame generation only with its own program beside the loader.
        assert_eq!(frame_generation_offered(Some(&kits)), vec![sb4_settings::FrameGeneration::Off]);
        std::fs::write(kits.join("fsr").join(sb4_hd::frame_generation_program("fsr").unwrap()), b"").unwrap();
        assert_eq!(frame_generation_offered(Some(&kits)), vec![sb4_settings::FrameGeneration::Off, sb4_settings::FrameGeneration::Fsr]);
        std::fs::create_dir_all(kits.join("xess")).unwrap();
        std::fs::write(kits.join("xess").join(sb4_hd::KIT_STAMP), b"").unwrap();
        std::fs::write(kits.join("xess").join(xess::PROGRAM), b"").unwrap();
        assert_eq!(offered(Some(&kits)), vec![sb4_settings::Upscaler::Off, sb4_settings::Upscaler::Fsr, sb4_settings::Upscaler::Xess]);
        std::fs::create_dir_all(kits.join("dlss")).unwrap();
        std::fs::write(kits.join("dlss").join(sb4_hd::KIT_STAMP), b"").unwrap();
        std::fs::write(kits.join("dlss").join(dlss::PROGRAM), b"").unwrap();
        assert_eq!(offered(Some(&kits)).last(), Some(&sb4_settings::Upscaler::Dlss));
        // DLSS's frame generation only with its plugin beside Streamline.
        assert_eq!(frame_generation_offered(Some(&kits)).last(), Some(&sb4_settings::FrameGeneration::Fsr));
        std::fs::write(kits.join("dlss").join(sb4_hd::frame_generation_program("dlss").unwrap()), b"").unwrap();
        assert_eq!(frame_generation_offered(Some(&kits)).last(), Some(&sb4_settings::FrameGeneration::Dlss));
        let _ = std::fs::remove_dir_all(&kits);
    }

    #[test]
    fn a_kits_wide_text_is_read_to_its_end() {
        let text: Vec<u16> = "FSR: hello".encode_utf16().chain([0, 65]).collect();
        assert_eq!(wide_text(text.as_ptr()), "FSR: hello");
        assert_eq!(wide_text(std::ptr::null()), "");
    }
}
