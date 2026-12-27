//! Keeps compiled shaders on disk, so only the first start has to compile them.
//!
//! wgpu 24 has no pipeline cache for Direct3D 12 and compiles every shader from
//! source at every start. It reaches `D3DCompile` through an import pointer, which this
//! module defines before the linker looks in the import library. The function behind it
//! answers from the folder or passes the call on to Windows. If a dependency ever
//! imports the compiler differently, Studio still works and only starts slowly, or
//! fails to link; `tests::compiled_shaders_are_kept` notices the first.
use sha2::{Digest, Sha256};
use std::{
    ffi::{c_char, c_void, CStr},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

/// Enough for the shaders of several versions, at a few megabytes in all.
const KEPT_FILES: usize = 100;
const CHECKSUM: usize = 32;
const E_FAIL: i32 = 0x8000_4005_u32 as i32;

type Compile = unsafe extern "system" fn(
    *const c_void,
    usize,
    *const c_char,
    *const c_void,
    *mut c_void,
    *const c_char,
    *const c_char,
    u32,
    u32,
    *mut *mut c_void,
    *mut *mut c_void,
) -> i32;
type CreateBlob = unsafe extern "system" fn(usize, *mut *mut c_void) -> i32;

/// The start of the function table of an `ID3DBlob`.
#[repr(C)]
struct BlobTable {
    unknown: [usize; 3],
    pointer: unsafe extern "system" fn(*mut c_void) -> *mut u8,
    size: unsafe extern "system" fn(*mut c_void) -> usize,
}

struct Compiler {
    compile: Compile,
    create_blob: CreateBlob,
}

/// The compiler that comes with Windows.
fn compiler() -> Option<&'static Compiler> {
    static COMPILER: OnceLock<Option<Compiler>> = OnceLock::new();
    COMPILER
        .get_or_init(|| unsafe {
            let name: Vec<u16> = "d3dcompiler_47.dll\0".encode_utf16().collect();
            let library = LoadLibraryExW(
                name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if library.is_null() {
                return None;
            }
            let compile = GetProcAddress(library, c"D3DCompile".as_ptr().cast())?;
            let create_blob = GetProcAddress(library, c"D3DCreateBlob".as_ptr().cast())?;
            Some(Compiler {
                compile: std::mem::transmute::<unsafe extern "system" fn() -> isize, Compile>(
                    compile,
                ),
                create_blob: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    CreateBlob,
                >(create_blob),
            })
        })
        .as_ref()
}

unsafe fn blob_bytes<'a>(blob: *mut c_void) -> &'a [u8] {
    let table = &**blob.cast::<*const BlobTable>();
    std::slice::from_raw_parts((table.pointer)(blob), (table.size)(blob))
}

/// The import pointer that wgpu calls the compiler through.
#[used]
#[export_name = "__imp_D3DCompile"]
static IMPORT: Compile = compile;

/// Takes the arguments of `D3DCompile`.
unsafe extern "system" fn compile(
    source: *const c_void,
    source_len: usize,
    source_name: *const c_char,
    defines: *const c_void,
    include: *mut c_void,
    entry: *const c_char,
    target: *const c_char,
    flags: u32,
    effect_flags: u32,
    code: *mut *mut c_void,
    errors: *mut *mut c_void,
) -> i32 {
    use crate::shader_progress::{compiler_stage, CACHE, COMPILING, LINKING};
    let report = |stage| {
        if !target.is_null() {
            compiler_stage(CStr::from_ptr(target).to_bytes(), stage);
        }
    };
    report(CACHE);
    let Some(compiler) = compiler() else {
        return E_FAIL;
    };
    // Nothing here uses macros or includes, and the key would not cover them.
    let name = (defines.is_null() && include.is_null() && !entry.is_null() && !target.is_null())
        .then(|| {
            let source = std::slice::from_raw_parts(source.cast::<u8>(), source_len);
            let entry = CStr::from_ptr(entry).to_bytes_with_nul();
            let target = CStr::from_ptr(target).to_bytes_with_nul();
            file_name(source, entry, target, [flags, effect_flags])
        });
    let file = name.as_ref().and_then(|name| Some(folder()?.join(name)));
    let shipped = || read(&shipped_folder()?.join(name.as_ref()?));
    if let Some(bytes) = file.as_deref().and_then(read).or_else(shipped) {
        let mut blob = std::ptr::null_mut();
        if (compiler.create_blob)(bytes.len(), &mut blob) >= 0 {
            let table = &**blob.cast::<*const BlobTable>();
            (table.pointer)(blob).copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            *code = blob;
            report(LINKING);
            return 0;
        }
    }
    report(COMPILING);
    let result = (compiler.compile)(
        source,
        source_len,
        source_name,
        defines,
        include,
        entry,
        target,
        flags,
        effect_flags,
        code,
        errors,
    );
    if result >= 0 {
        report(LINKING);
    }
    if let (0.., Some(file), false) = (result, file, (*code).is_null()) {
        // A full or locked disk only costs the next start some time.
        let _ = write(&file, blob_bytes(*code));
    }
    result
}

fn folder() -> Option<PathBuf> {
    if let Some(folder) = FILLING.get() {
        return Some(folder.clone());
    }
    std::env::var_os("LOCALAPPDATA")
        .map(|root| PathBuf::from(root).join("Pigment Studio").join("shaders"))
}

/// Releases come with their shaders, so even the first start is quick.
fn shipped_folder() -> Option<PathBuf> {
    if FILLING.get().is_some() {
        return None;
    }
    Some(std::env::current_exe().ok()?.parent()?.join("shaders"))
}

/// Compiles everything Studio may need into `folder`, for a release to ship.
pub fn fill(folder: &Path) -> Result<(), String> {
    FILLING
        .set(folder.to_owned())
        .map_err(|_| "Already compiling.")?;
    let instance = crate::instance();
    let (device, ..) = pollster::block_on(crate::gpu::device(&instance, None))?;
    crate::gpu::compile_everything(&device);
    let count = fs::read_dir(folder).map_err(|e| e.to_string())?.count();
    println!("Compiled {count} shaders into {}.", folder.display());
    Ok(())
}

static FILLING: OnceLock<PathBuf> = OnceLock::new();

fn file_name(source: &[u8], entry: &[u8], target: &[u8], flags: [u32; 2]) -> String {
    let mut hash = Sha256::new();
    hash.update(entry);
    hash.update(target);
    hash.update(flags[0].to_le_bytes());
    hash.update(flags[1].to_le_bytes());
    hash.update(source);
    format!("{:x}.dxbc", hash.finalize())
}

/// The compiled shader, unless the file is missing or damaged.
fn read(path: &Path) -> Option<Vec<u8>> {
    let mut file = fs::read(path).ok()?;
    if file.len() <= CHECKSUM {
        return None;
    }
    let bytes = file.split_off(CHECKSUM);
    if Sha256::digest(&bytes)[..] != file[..] {
        return None;
    }
    // Marks it as in use, so pruning takes older ones first.
    if let Ok(file) = fs::File::options().write(true).open(path) {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
    Some(bytes)
}

fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = path.parent().expect("shader folder");
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(&Sha256::digest(bytes))?;
    file.write_all(bytes)?;
    file.persist(path)?;
    prune(folder)
}

fn prune(folder: &Path) -> std::io::Result<()> {
    let mut files: Vec<_> = fs::read_dir(folder)?
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|kind| kind == "dxbc"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    files.sort_unstable_by(|a, b| b.cmp(a));
    for (_, path) in files.iter().skip(KEPT_FILES) {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_shaders_are_compiled_again() {
        let dir = tempfile::tempdir().unwrap();
        let path =
            dir.path()
                .join("shaders")
                .join(file_name(b"source", b"main\0", b"cs_5_1\0", [1, 0]));
        assert_eq!(read(&path), None);
        write(&path, b"compiled").unwrap();
        assert_eq!(read(&path).as_deref(), Some(&b"compiled"[..]));
        let mut file = fs::read(&path).unwrap();
        *file.last_mut().unwrap() ^= 1;
        fs::write(&path, &file).unwrap();
        assert_eq!(read(&path), None);
        fs::write(&path, &file[..10]).unwrap();
        assert_eq!(read(&path), None);
        fs::write(&path, &file[..CHECKSUM]).unwrap();
        assert_eq!(read(&path), None);
    }

    #[test]
    fn every_input_of_the_compiler_changes_the_file() {
        let name = file_name(b"source", b"main\0", b"cs_5_1\0", [1, 0]);
        for other in [
            file_name(b"sourcf", b"main\0", b"cs_5_1\0", [1, 0]),
            file_name(b"source", b"mail\0", b"cs_5_1\0", [1, 0]),
            file_name(b"source", b"main\0", b"cs_5_0\0", [1, 0]),
            file_name(b"source", b"main\0", b"cs_5_1\0", [0, 1]),
        ] {
            assert_ne!(name, other);
        }
    }

    #[test]
    fn only_recent_shaders_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH;
        for i in 0..KEPT_FILES as u64 + 3 {
            let path = dir.path().join(format!("{i}.dxbc"));
            let file = fs::File::create(path).unwrap();
            file.set_modified(old + std::time::Duration::from_secs(1000 + i))
                .unwrap();
        }
        fs::write(dir.path().join("other.txt"), "stays").unwrap();
        prune(dir.path()).unwrap();
        assert!(!dir.path().join("2.dxbc").exists());
        assert!(dir.path().join("3.dxbc").exists());
        assert!(dir.path().join("other.txt").exists());
    }

    /// Asks through the same binding as wgpu, which fails if the link changes.
    #[test]
    fn compiled_shaders_are_kept() {
        use windows::{core::PCSTR, Win32::Graphics::Direct3D::Fxc};
        // A new source each time, so the first answer has to come from the compiler.
        let source = format!(
            "RWByteAddressBuffer o : register(u0); [numthreads(1,1,1)] void main() {{ o.Store(0, {}u); }}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_nanos()
        );
        let compile = || unsafe {
            let mut code = None;
            Fxc::D3DCompile(
                source.as_ptr().cast(),
                source.len(),
                PCSTR::null(),
                None,
                None,
                PCSTR(c"main".as_ptr().cast()),
                PCSTR(c"cs_5_1".as_ptr().cast()),
                0,
                0,
                &mut code,
                None,
            )
            .unwrap();
            let code = code.unwrap();
            std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize())
                .to_vec()
        };
        let file =
            folder()
                .unwrap()
                .join(file_name(source.as_bytes(), b"main\0", b"cs_5_1\0", [0, 0]));
        let compiled = compile();
        assert_eq!(read(&file).as_ref(), Some(&compiled));
        assert_eq!(compile(), compiled);
        fs::remove_file(file).unwrap();
    }
}
