use std::fs::{File, Metadata, OpenOptions};
use std::io::Read;
use std::path::Path;

pub(super) fn read_bytes(path: &Path, max_bytes: usize) -> Result<Vec<u8>, String> {
    let file_error = |error: std::io::Error| error.to_string();
    check_path(path)?;
    // Avoid opening an existing special file at all. The flags and metadata
    // check below also cover a replacement between this check and the open.
    check_regular_file(&std::fs::symlink_metadata(path).map_err(file_error)?)?;
    let file = open_file(path).map_err(file_error)?;
    let metadata = file.metadata().map_err(file_error)?;
    check_regular_file(&metadata)?;
    if metadata.len() > max_bytes as u64 {
        return Err(size_error(max_bytes));
    }

    read_bounded(file, max_bytes)
}

pub(super) fn read_text(path: &Path, max_bytes: usize) -> Result<String, String> {
    String::from_utf8(read_bytes(path, max_bytes)?)
        .map_err(|_| "File contents must be valid UTF-8".into())
}

fn read_bounded(reader: impl Read, max_bytes: usize) -> Result<Vec<u8>, String> {
    // The extra byte detects growth beyond the limit after the metadata check.
    let mut data = Vec::new();
    reader
        .take(max_bytes as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|error| error.to_string())?;
    if data.len() > max_bytes {
        return Err(size_error(max_bytes));
    }
    Ok(data)
}

fn size_error(max_bytes: usize) -> String {
    format!("File exceeds the {max_bytes}-byte import limit")
}

pub(super) fn check_regular_file(metadata: &Metadata) -> Result<(), String> {
    if !metadata.is_file() || is_reparse_point(metadata) {
        return Err("File must be a regular file".into());
    }
    Ok(())
}

pub(super) fn check_path(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    check_windows_path(path)?;
    #[cfg(not(windows))]
    let _ = path;
    Ok(())
}

#[cfg(windows)]
fn is_reparse_point(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_metadata: &Metadata) -> bool {
    false
}

fn open_file(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

#[cfg(windows)]
fn check_windows_path(path: &Path) -> Result<(), String> {
    use std::path::{Component, Prefix};

    let mut components = path.components();
    let has_drive_letter = matches!(
        components.next(),
        Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
    );
    if !has_drive_letter {
        return Err("File path must use a Windows drive letter".into());
    }
    if components
        .any(|part| matches!(part, Component::Normal(name) if name.to_string_lossy().contains(':')))
    {
        return Err("File path must not specify an alternate data stream".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regular_file_limit_is_inclusive_and_counts_utf8_bytes() {
        let path =
            std::env::temp_dir().join(format!("900sheets-import-limit-{}.csv", std::process::id()));
        std::fs::write(&path, "abé").unwrap();
        let at_limit = read_text(&path, 4);
        let over_limit = read_text(&path, 3);
        std::fs::write(&path, [0xff]).unwrap();
        let invalid_text = read_text(&path, 1);
        let binary = read_bytes(&path, 1);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(at_limit.unwrap(), "abé");
        assert_eq!(over_limit.unwrap_err(), size_error(3));
        assert!(invalid_text.unwrap_err().contains("UTF-8"));
        assert_eq!(binary.unwrap(), [0xff]);
    }

    #[test]
    fn streamed_read_detects_extra_bytes_and_stops() {
        let mut source = std::io::Cursor::new(b"abcdefghij");
        assert_eq!(read_bounded(&mut source, 3).unwrap_err(), size_error(3));
        assert_eq!(source.position(), 4);
    }

    #[test]
    fn directory_is_rejected() {
        assert!(read_bytes(&std::env::temp_dir(), 10)
            .unwrap_err()
            .contains("regular file"));
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_file_is_rejected_and_symlinked_parent_is_supported() {
        use std::os::unix::fs::symlink;

        let root =
            std::env::temp_dir().join(format!("900sheets-import-links-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let folder = root.join("documents");
        std::fs::create_dir(&folder).unwrap();
        let data = folder.join("data.csv");
        std::fs::write(&data, b"value").unwrap();
        let linked_file = root.join("file-alias.csv");
        symlink(&data, &linked_file).unwrap();
        let linked_folder = root.join("folder-alias");
        symlink(&folder, &linked_folder).unwrap();

        let through_file = read_bytes(&linked_file, 5);
        let through_folder = read_bytes(&linked_folder.join("data.csv"), 5);
        std::fs::remove_dir_all(&root).unwrap();

        assert!(through_file.unwrap_err().contains("regular file"));
        assert_eq!(through_folder.unwrap(), b"value");
    }
}
