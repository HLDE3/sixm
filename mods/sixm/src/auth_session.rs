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

pub fn register(vm: &sixm_script::Vm, path: PathBuf) -> Result<(), String> {
    let scope = path.to_string_lossy().as_bytes().to_vec();
    let (read_path, read_scope) = (path.clone(), scope.clone());
    vm.function("auth_session", "get", move |_, ()| {
        let result = std::fs::read(&read_path).ok().filter(|v| v.len() <= 4096)
            .and_then(|v| protect(&v, &read_scope, false).ok()).and_then(|v| String::from_utf8(v).ok()).filter(|v| token(v));
        Ok(result)
    })?;
    let save_path = path.clone();
    vm.function("auth_session", "set", move |_, value: String| {
        if !token(&value) { return Err(mlua::Error::runtime("Invalid remembered session")); }
        let bytes = protect(value.as_bytes(), &scope, true).map_err(mlua::Error::runtime)?;
        let parent = save_path.parent().ok_or_else(|| mlua::Error::runtime("Missing session folder"))?;
        std::fs::create_dir_all(parent).map_err(mlua::Error::external)?;
        let mut file = tempfile::NamedTempFile::new_in(parent).map_err(mlua::Error::external)?;
        use std::io::Write;
        file.write_all(&bytes).map_err(mlua::Error::external)?;
        file.as_file().sync_all().map_err(mlua::Error::external)?;
        file.persist(&save_path).map_err(mlua::Error::external)?;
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
