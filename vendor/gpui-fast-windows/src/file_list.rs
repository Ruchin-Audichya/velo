/// Velo: DROPFILES followed by a double-NUL-terminated UTF-16 path list.
/// Serialize the five DWORDs explicitly to avoid uninitialized padding.
pub(crate) fn drop_files(paths: &[std::path::PathBuf]) -> Result<Vec<u16>, &'static str> {
    use std::os::windows::ffi::OsStrExt;
    let mut words = vec![20, 0, 0, 0, 0, 0, 0, 0, 1, 0];
    for path in paths {
        if !path.is_absolute() {
            return Err("clipboard file needs an absolute path");
        }
        let start = words.len();
        words.extend(path.as_os_str().encode_wide());
        if words[start..].contains(&0) {
            return Err("embedded NUL in clipboard path");
        }
        words.push(0);
    }
    words.push(0);
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn DragQueryFileW(drop: *const u16, index: u32, name: *mut u16, len: u32) -> u32;
    }
    #[test]
    fn windows_reads_multiple_unicode_files_without_changing_the_clipboard() {
        let names = [r"C:\notes\one file.pdf", r"C:\notes\नमस्ते 🎧.wav"];
        let data = drop_files(&names.map(Into::into)).unwrap();
        // HDROP accepts a fixed memory block. Keep it live through both queries.
        unsafe {
            assert_eq!(
                DragQueryFileW(data.as_ptr(), u32::MAX, std::ptr::null_mut(), 0),
                2
            );
            for (i, expected) in names.iter().enumerate() {
                let mut buf = [0u16; 128];
                let len = DragQueryFileW(data.as_ptr(), i as u32, buf.as_mut_ptr(), 128);
                assert_eq!(String::from_utf16(&buf[..len as usize]).unwrap(), *expected);
            }
        }
    }
    #[test]
    fn rejects_ambiguous_or_injected_paths() {
        assert!(drop_files(&["relative.txt".into()]).is_err());
        assert!(drop_files(&["C:\\a\0b".into()]).is_err());
    }
}
