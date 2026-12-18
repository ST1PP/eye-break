//! Inicio con Windows (Fase 7): valor `EyeBreak` en
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//!
//! No requiere permisos de administrador y no toca el `.ini`: el registro es
//! la única fuente de verdad del estado.

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::{Error, Result, w};

/// ¿Está Eye Break configurado para arrancar con Windows?
pub fn is_enabled() -> bool {
    let Some(exe) = exe_path() else {
        return false;
    };
    match read_value() {
        Some(value) => value.eq_ignore_ascii_case(&command(&exe)),
        None => false,
    }
}

/// Activa o desactiva el arranque automático con la ruta actual del `.exe`.
pub fn set_enabled(enabled: bool) -> Result<()> {
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            None,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(Error::from(status));
    }

    let result = if enabled {
        let exe = exe_path().ok_or_else(|| Error::from(ERROR_FILE_NOT_FOUND))?;
        let data: Vec<u8> = command(&exe)
            .encode_utf16()
            .chain(std::iter::once(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        let status =
            unsafe { RegSetValueExW(key, w!("EyeBreak"), None, REG_SZ, Some(data.as_slice())) };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(Error::from(status))
        }
    } else {
        let status = unsafe { RegDeleteValueW(key, w!("EyeBreak")) };
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(Error::from(status))
        }
    };

    unsafe {
        let _ = RegCloseKey(key);
    }
    result
}

fn exe_path() -> Option<String> {
    let mut buffer = vec![0u16; 2048];
    let length = unsafe { GetModuleFileNameW(None, &mut buffer) } as usize;
    if length == 0 || length >= buffer.len() {
        return None;
    }
    Some(String::from_utf16_lossy(&buffer[..length]))
}

/// Comando que Windows ejecuta al iniciar sesión (ruta entre comillas).
fn command(exe: &str) -> String {
    format!("\"{exe}\"")
}

fn read_value() -> Option<String> {
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            None,
            KEY_QUERY_VALUE,
            &mut key,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }

    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key,
            w!("EyeBreak"),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    let value = if status == ERROR_SUCCESS && kind == REG_SZ && size >= 2 {
        let mut data = vec![0u8; size as usize];
        let status = unsafe {
            RegQueryValueExW(
                key,
                w!("EyeBreak"),
                None,
                None,
                Some(data.as_mut_ptr()),
                Some(&mut size),
            )
        };
        if status == ERROR_SUCCESS {
            let wide: Vec<u16> = data[..size as usize]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .take_while(|&unit| unit != 0)
                .collect();
            Some(String::from_utf16_lossy(&wide))
        } else {
            None
        }
    } else {
        None
    };

    unsafe {
        let _ = RegCloseKey(key);
    }
    value
}
