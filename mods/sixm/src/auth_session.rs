//! SlopRP remembered credential: current-user DPAPI, scoped by server certificate.
use std::{path::PathBuf, ptr};

#[repr(C)]
struct Blob { size: u32, data: *mut u8 }
#[link(name = "crypt32")]
unsafe extern "system" {
    fn CryptProtectData(input: *const Blob, description: *const u16, entropy: *const Blob, reserved: *mut u8, prompt: *mut u8, flags: u32, output: *mut Blob) -> i32;
    fn CryptUnprotectData(input: *const Blob, description: *mut *mut u16, entropy: *const Blob, reserved: *mut u8, prompt: *mut u8, flags: u32, output: *mut Blob) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" { fn LocalFree(memory: *mut u8) -> *mut u8; }

fn protect(bytes: &[u8], scope: &[u8], save: bool) -> Result<Vec<u8>, String> {
    let input = Blob { size: bytes.len() as u32, data: bytes.as_ptr() as *mut u8 };
    let entropy = Blob { size: scope.len() as u32, data: scope.as_ptr() as *mut u8 };
    let mut output = Blob { size: 0, data: ptr::null_mut() };
    let ok = unsafe { if save {
        CryptProtectData(&input, ptr::null(), &entropy, ptr::null_mut(), ptr::null_mut(), 1, &mut output)
    } else {
        CryptUnprotectData(&input, ptr::null_mut(), &entropy, ptr::null_mut(), ptr::null_mut(), 1, &mut output)
    }};
    if ok == 0 { return Err("Windows could not protect or open the remembered session".into()); }
    let result = unsafe { std::slice::from_raw_parts(output.data, output.size as usize).to_vec() };
    unsafe { LocalFree(output.data); }
    Ok(result)
}
fn token(value: &str) -> bool { value.len() == 64 && value.bytes().all(|c| c.is_ascii_hexdigit()) }

fn read_token(path: &std::path::Path) -> Option<String> {
    std::fs::read(path).ok().filter(|v| v.len() <= 4096)
        .and_then(|v| protect(&v, path.to_string_lossy().as_bytes(), false).ok())
        .and_then(|v| String::from_utf8(v).ok()).filter(|v| token(v))
}

fn write_token(path: &std::path::Path, value: &str, replace: bool) -> Result<(), String> {
    let bytes = protect(value.as_bytes(), path.to_string_lossy().as_bytes(), true)?;
    let parent = path.parent().ok_or("Missing session folder")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    use std::io::Write;
    file.write_all(&bytes).map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(|e| e.to_string())?;
    if replace { file.persist(path) } else { file.persist_noclobber(path) }.map_err(|e| e.to_string())?;
    Ok(())
}

fn migrate(legacy: &std::path::Path, path: &std::path::Path) -> Result<bool, String> {
    if path == legacy { return Ok(false); }
    if path.exists() {
        if read_token(path).is_some() && legacy.exists() {
            std::fs::remove_file(legacy).map_err(|e| e.to_string())?;
        }
        return Ok(false);
    }
    let Some(value) = read_token(legacy) else { return Ok(false) };
    // DPAPI entropy includes the full path: decrypt and reseal rather than copy.
    write_token(path, &value, false)?;
    std::fs::remove_file(legacy).map_err(|e| e.to_string())?;
    Ok(true)
}

fn user_path(root: &std::path::Path, legacy: &std::path::Path) -> Result<PathBuf, String> {
    if !root.is_absolute() { return Err("SlopRP user data folder must be absolute".into()); }
    let server = legacy.parent().and_then(|p| p.file_name()).ok_or("Missing server certificate scope")?;
    Ok(root.join("auth").join(server).join("session.dpapi"))
}

pub fn register_user(m: &larp_mod_api::Mod, vm: &sixm_script::Vm, legacy: PathBuf) -> Result<(), String> {
    let root = std::env::var_os("SLOPRP_USER_DATA_DIR").map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("SlopRP")))
        .ok_or("Missing SlopRP user data folder")?;
    let path = user_path(&root, &legacy)?;
    match migrate(&legacy, &path) {
        Ok(true) => m.log("auth_session: remembered session migrated to SlopRP user data"),
        Ok(false) => (),
        Err(_) => m.log("auth_session: migration failed; password sign-in remains available"),
    }
    register(vm, path)
}

pub fn register(vm: &sixm_script::Vm, path: PathBuf) -> Result<(), String> {
    let read_path = path.clone();
    vm.function("auth_session", "get", move |_, ()| {
        Ok(read_token(&read_path))
    })?;
    let save_path = path.clone();
    vm.function("auth_session", "set", move |_, value: String| {
        if !token(&value) { return Err(mlua::Error::runtime("Invalid remembered session")); }
        write_token(&save_path, &value, true).map_err(mlua::Error::runtime)?;
        Ok(())
    })?;
    vm.function("auth_session", "clear", move |_, ()| {
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(mlua::Error::external(error)),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slop_auth_migrates_user_storage_with_new_dpapi_scope() {
        let directory = tempfile::tempdir().unwrap();
        let legacy = directory.path().join("project/kept/server-a/slop-core.session.dpapi");
        let root = directory.path().join("user/SlopRP");
        let path = user_path(&root, &legacy).unwrap();
        assert_eq!(path, root.join("auth/server-a/session.dpapi"));
        assert_ne!(path, user_path(&root, &directory.path().join("kept/server-b/slop-core.session.dpapi")).unwrap());
        let value = "ab".repeat(32);
        write_token(&legacy, &value, true).unwrap();
        assert!(migrate(&legacy, &path).unwrap());
        assert!(!legacy.exists());
        assert_eq!(read_token(&path), Some(value.clone()));
        let sealed = std::fs::read(&path).unwrap();
        assert!(protect(&sealed, legacy.to_string_lossy().as_bytes(), false).is_err());
        write_token(&legacy, &"cd".repeat(32), true).unwrap();
        assert!(!migrate(&legacy, &path).unwrap());
        assert_eq!(read_token(&path), Some(value));
        assert!(!legacy.exists());
        assert!(user_path(std::path::Path::new("relative"), &legacy).is_err());
    }
    #[test]
    fn slop_auth_dpapi_requires_same_user_scope_and_unmodified_ciphertext() {
        let secret = "ab".repeat(32);
        let sealed = protect(secret.as_bytes(), b"server-a", true).unwrap();
        assert_ne!(sealed, secret.as_bytes());
        assert_eq!(protect(&sealed, b"server-a", false).unwrap(), secret.as_bytes());
        assert!(protect(&sealed, b"server-b", false).is_err());
        let mut altered = sealed; let last = altered.len()-1; altered[last] ^= 1;
        assert!(protect(&altered, b"server-a", false).is_err());
    }
    #[test]
    fn slop_auth_dpapi_survives_vm_restart_rotates_and_clears() {
        use sixm_script::{Vm, Limits};
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("server-a/session.dpapi");
        let first = Vm::new("slop-core", Limits::CLIENT, |_| {}).unwrap();
        register(&first, path.clone()).unwrap();
        assert_eq!(first.eval("return auth_session.get()").unwrap(), serde_json::Value::Null);
        first.eval("auth_session.set(string.rep('ab', 32))").unwrap();
        assert!(!std::fs::read(&path).unwrap().windows(64).any(|s| s == "ab".repeat(32).as_bytes()));
        drop(first);
        let second = Vm::new("slop-core", Limits::CLIENT, |_| {}).unwrap();
        register(&second, path.clone()).unwrap();
        assert_eq!(second.eval("return auth_session.get()").unwrap(), serde_json::json!("ab".repeat(32)));
        second.eval("auth_session.set(string.rep('cd', 32))").unwrap();
        assert_eq!(second.eval("return auth_session.get()").unwrap(), serde_json::json!("cd".repeat(32)));
        assert!(second.eval("auth_session.set('password')").is_err());
        second.eval("auth_session.clear()").unwrap();
        assert!(!path.exists());
    }
}
