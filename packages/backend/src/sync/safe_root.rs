//! Race-free containment for materializing wire paths.
//!
//! [`SafeRoot`] holds an open handle on the mirror root and performs every
//! create, write, rename and delete relative to directory handles: on Linux
//! `openat2(RESOLVE_IN_ROOT | RESOLVE_NO_SYMLINKS)`, falling back to
//! `openat(O_NOFOLLOW)` walks. A symlink component is refused, so no operation
//! resolves outside the root even while directories are swapped mid-operation.
//! Writes create a fresh inode and `rename` it into place.
//!
//! See `specs/sync-reconciliation.md` for the containment contract.
use std::{
    fmt,
    path::{Path, PathBuf},
};

use bytes::Bytes;

use crate::sync::safe_path::SafeRelativePath;

/// A validated local relative path: non-empty name segments with no NUL, no
/// `/`, and no `.` or `..`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct LocalRelPath {
    segments: Vec<Vec<u8>>,
}

impl LocalRelPath {
    pub fn parse(segments: Vec<Vec<u8>>) -> Result<Self, ContainmentError> {
        let path = Self { segments };
        for segment in &path.segments {
            if segment.is_empty()
                || segment == b"."
                || segment == b".."
                || segment.contains(&b'\0')
                || segment.contains(&b'/')
            {
                return Err(ContainmentError::EscapesRoot(path.as_pathbuf()));
            }
        }
        Ok(path)
    }

    /// The byte-exact identity local path of a wire path.
    pub fn from_wire(wire: &SafeRelativePath) -> Self {
        Self {
            segments: wire.segments().map(|s| s.to_vec()).collect(),
        }
    }

    pub fn segments(&self) -> impl Iterator<Item = &[u8]> {
        self.segments.iter().map(|s| s.as_slice())
    }

    pub fn file_name(&self) -> &[u8] {
        self.segments.last().map(|s| s.as_slice()).unwrap_or(&[])
    }

    pub fn parent(&self) -> Option<LocalRelPath> {
        if self.segments.len() < 2 {
            return None;
        }
        Some(LocalRelPath {
            segments: self.segments[..self.segments.len() - 1].to_vec(),
        })
    }

    pub fn join_segment(&self, name: &[u8]) -> Result<LocalRelPath, ContainmentError> {
        let mut segments = self.segments.clone();
        segments.push(name.to_vec());
        Self::parse(segments)
    }

    pub fn as_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, segment) in self.segments.iter().enumerate() {
            if i > 0 {
                out.push(b'/');
            }
            out.extend_from_slice(segment);
        }
        out
    }

    pub fn as_pathbuf(&self) -> PathBuf {
        self.to_path()
    }

    pub fn to_path(&self) -> PathBuf {
        let mut path = PathBuf::new();
        for segment in &self.segments {
            #[cfg(unix)]
            {
                use std::os::unix::ffi::OsStringExt;
                path.push(std::ffi::OsString::from_vec(segment.clone()));
            }
            #[cfg(not(unix))]
            {
                path.push(String::from_utf8_lossy(segment).into_owned());
            }
        }
        path
    }
}

#[derive(Debug)]
pub enum ContainmentError {
    EscapesRoot(PathBuf),
    NotADirectory(PathBuf),
    /// A symlink sits in the parent chain or at the target: the operation is
    /// refused and the entry is recorded as not materialized.
    SymlinkRefused(PathBuf),
    /// The create target already exists (create-new semantics).
    AlreadyExists(PathBuf),
    Io(std::io::Error),
}

impl ContainmentError {
    /// True when the refusal came from a symlink inside the root.
    pub fn is_symlink_refusal(&self) -> bool {
        matches!(self, ContainmentError::SymlinkRefused(_))
    }
}

impl fmt::Display for ContainmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EscapesRoot(path) => {
                write!(
                    f,
                    "path resolves outside the mirror root: {}",
                    path.display()
                )
            }
            Self::NotADirectory(path) => {
                write!(f, "path component is not a directory: {}", path.display())
            }
            Self::SymlinkRefused(path) => {
                write!(
                    f,
                    "symlink refused at or inside the mirror root: {}",
                    path.display()
                )
            }
            Self::AlreadyExists(path) => {
                write!(f, "target already exists: {}", path.display())
            }
            Self::Io(err) => write!(f, "filesystem operation failed: {err}"),
        }
    }
}

impl std::error::Error for ContainmentError {}

/// Size of the buffer a file's bytes are streamed through when they are
/// written to their destination. Independent of the file's size.
pub const STREAM_CHUNK: usize = 256 * 1024;

/// A source of a file's bytes, consumed by [`SafeRoot::write_atomic_from_chunks`].
///
/// The apply phase is synchronous, so a source hands over its bytes
/// synchronously and does its own async work behind the call: a blob source
/// reads from the store on the runtime and blocks the caller for the next
/// chunk. A source that fails mid-file reports the error and the destination
/// write is abandoned, so a truncated file is never renamed into place.
pub trait ChunkSource: fmt::Debug + Send {
    /// The file's complete length, used to detect a short source.
    fn expected_len(&self) -> u64;

    /// The next chunk, `None` at the end, or an error that aborts the write.
    fn next_chunk(&mut self) -> Option<std::io::Result<Bytes>>;

    /// Restart from the beginning.
    ///
    /// A write can need a second pass: a `CreateNew` whose target is occupied
    /// by a case-fold collision is retried under an alias. Re-reading the
    /// source beats buffering the file in memory.
    fn rewind(&mut self) -> std::io::Result<()>;
}

/// How a target name may be occupied by the write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteMode {
    /// Replace an existing regular entry (updates).
    Replace,
    /// Refuse to replace any existing entry (creates).
    CreateNew,
}

/// A filesystem root that validated local paths may be materialized under,
/// with all operations bound to directory handles.
pub struct SafeRoot {
    canonical_root: PathBuf,
    handle: OwnedDirFd,
}

impl SafeRoot {
    /// Anchor the root by resolving it to its canonical filesystem location
    /// and opening it as a directory handle.
    pub fn new(root: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(root)?;
        let canonical_root = std::fs::canonicalize(root)?;
        let handle = open_root(&canonical_root)?;
        Ok(Self {
            canonical_root,
            handle,
        })
    }

    pub fn canonical(&self) -> &Path {
        &self.canonical_root
    }

    /// Create every directory of `rel` inside the root; a symlink anywhere in
    /// the chain is refused.
    pub fn ensure_dir_all(&self, rel: &LocalRelPath) -> Result<(), ContainmentError> {
        let mut segments = Vec::new();
        for segment in rel.segments() {
            segments.push(segment.to_vec());
            let partial = LocalRelPath::parse(segments.clone())?;
            self.open_dir(&partial, true)?;
        }
        Ok(())
    }

    /// Write `bytes` to `rel` via a temporary file plus rename, so the target
    /// is always a fresh inode and a hardlinked outside file is never
    /// modified through. An existing symlink at the target is refused.
    pub fn write_atomic(
        &self,
        rel: &LocalRelPath,
        bytes: &[u8],
        mode: WriteMode,
    ) -> Result<(), ContainmentError> {
        self.write_atomic_with(rel, mode, |temp| write_and_sync(temp, bytes))
    }

    /// Write the file at `source` to `rel` through a temporary file plus
    /// rename, streaming it in fixed-size chunks so resident memory stays flat
    /// in file size.
    pub fn write_atomic_from_path(
        &self,
        rel: &LocalRelPath,
        source: &Path,
        mode: WriteMode,
    ) -> Result<(), ContainmentError> {
        self.write_atomic_with(rel, mode, |temp| write_and_sync_from_path(temp, source))
    }

    /// Write the bytes of `source` to `rel` through a temporary file plus
    /// rename, streaming them so resident memory stays flat in file size.
    ///
    /// The temp file is created through the parent's directory handle and
    /// renamed into place exactly as [`Self::write_atomic_from_path`] does, so
    /// containment, the symlink refusal and `RENAME_NOREPLACE` all hold. The
    /// source is rewound rather than buffered when the write needs a second
    /// pass.
    pub fn write_atomic_from_chunks(
        &self,
        rel: &LocalRelPath,
        source: &mut dyn ChunkSource,
        mode: WriteMode,
    ) -> Result<(), ContainmentError> {
        source.rewind().map_err(ContainmentError::Io)?;
        self.write_atomic_with(rel, mode, |temp| write_and_sync_from_chunks(temp, source))
    }

    fn write_atomic_with(
        &self,
        rel: &LocalRelPath,
        mode: WriteMode,
        fill: impl FnOnce(std::os::fd::OwnedFd) -> std::io::Result<()>,
    ) -> Result<(), ContainmentError> {
        let name = rel.file_name();
        let parent = self.open_dir(&rel.parent().unwrap_or_default(), true)?;
        self.refuse_symlink_at(&parent, name)?;

        let temp_name = next_temp_name();
        let temp = create_temp(&parent, &temp_name)?;
        if let Err(err) = fill(temp) {
            let _ = remove_at(&parent, &temp_name);
            return Err(ContainmentError::Io(err));
        }

        let rename_result = match mode {
            WriteMode::CreateNew => rename_noreplace(&parent, &temp_name, &parent, name),
            WriteMode::Replace => rename_at(&parent, &temp_name, &parent, name),
        };
        match rename_result {
            Ok(()) => Ok(()),
            Err(err) => {
                let _ = remove_at(&parent, &temp_name);
                Err(err)
            }
        }
    }

    /// Remove the file at `rel`. A symlink at the target is refused; the
    /// parent chain must be real directories inside the root.
    pub fn remove_file(&self, rel: &LocalRelPath) -> Result<(), ContainmentError> {
        let name = rel.file_name();
        let parent = self.open_dir(&rel.parent().unwrap_or_default(), false)?;
        self.refuse_symlink_at(&parent, name)?;
        remove_at(&parent, name)
    }

    /// Remove the empty directory at `rel`, bound to the parent's directory
    /// handle. A symlink in the parent chain is refused, and a symlink at
    /// the target is never followed (`unlinkat` with `AT_REMOVEDIR` rejects
    /// it rather than unlinking the link).
    pub fn remove_dir(&self, rel: &LocalRelPath) -> Result<(), ContainmentError> {
        let parent = self.open_dir(&rel.parent().unwrap_or_default(), false)?;
        remove_dir_at(&parent, rel.file_name())
    }

    /// Rename `from` to `to`, both bound to directory handles. Neither the
    /// parent chains nor the targets may be symlinks.
    pub fn rename(&self, from: &LocalRelPath, to: &LocalRelPath) -> Result<(), ContainmentError> {
        let from_parent = self.open_dir(&from.parent().unwrap_or_default(), false)?;
        self.refuse_symlink_at(&from_parent, from.file_name())?;
        let to_parent = self.open_dir(&to.parent().unwrap_or_default(), false)?;
        self.refuse_symlink_at(&to_parent, to.file_name())?;
        rename_at(&from_parent, from.file_name(), &to_parent, to.file_name())
    }

    /// True when a directory occupies `rel`. Advisory input for create
    /// collision handling — a failed `CreateNew` tells a local file blocking
    /// the shared path apart from a directory the write cannot replace, and
    /// the write that follows stays bound to directory handles.
    pub fn is_dir(&self, rel: &LocalRelPath) -> Result<bool, ContainmentError> {
        let path = self.canonical_root.join(rel.to_path());
        match std::fs::symlink_metadata(&path) {
            Ok(md) => Ok(md.is_dir()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(err) => Err(ContainmentError::Io(err)),
        }
    }

    /// Name bytes of the entries inside the directory `dir` (the empty path
    /// is the root itself). Advisory input for collision detection only —
    /// every write is still bound to its directory handle. A directory that
    /// does not exist yet simply has no entries.
    pub fn list_dir(&self, dir: &LocalRelPath) -> Result<Vec<Vec<u8>>, ContainmentError> {
        if let Err(err) = self.open_dir(dir, false) {
            return match err {
                ContainmentError::Io(io_err) if io_err.kind() == std::io::ErrorKind::NotFound => {
                    Ok(Vec::new())
                }
                other => Err(other),
            };
        }
        let path = self.canonical_root.join(dir.to_path());
        let mut names = Vec::new();
        match std::fs::read_dir(&path) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    names.push(entry.file_name().into_encoded_bytes());
                }
                Ok(names)
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(names),
            Err(err) => Err(ContainmentError::Io(err)),
        }
    }

    fn refuse_symlink_at(&self, parent: &OwnedDirFd, name: &[u8]) -> Result<(), ContainmentError> {
        match lstat_at(parent, name)? {
            Some(FileType::Symlink) => Err(ContainmentError::SymlinkRefused(
                self.canonical_root
                    .join(String::from_utf8_lossy(name).as_ref()),
            )),
            _ => Ok(()),
        }
    }

    fn open_dir(&self, rel: &LocalRelPath, create: bool) -> Result<OwnedDirFd, ContainmentError> {
        let mut current = self.handle.try_clone()?;
        for segment in rel.segments() {
            if create {
                match mkdir_at(&current, segment) {
                    Ok(()) => {}
                    Err(ContainmentError::Io(err))
                        if err.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(err) => return Err(err),
                }
            }
            current = open_dir_at(&current, segment)?;
        }
        Ok(current)
    }
}

// ── handle-based primitives ──────────────────────────────────────────────────

#[cfg(unix)]
mod platform {
    use std::{
        ffi::CString,
        io,
        os::unix::io::{AsRawFd, FromRawFd, OwnedFd},
        sync::atomic::{AtomicBool, Ordering},
    };

    use super::ContainmentError;

    pub struct OwnedDirFd(pub OwnedFd);

    impl OwnedDirFd {
        pub fn try_clone(&self) -> Result<Self, ContainmentError> {
            self.0
                .try_clone()
                .map(OwnedDirFd)
                .map_err(ContainmentError::Io)
        }
    }

    pub fn open_root(path: &std::path::Path) -> io::Result<OwnedDirFd> {
        use std::os::unix::ffi::OsStrExt;
        let c = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::other("root path contains NUL"))?;
        let fd = unsafe {
            libc::open(
                c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedDirFd(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    fn c_name(name: &[u8]) -> Result<CString, ContainmentError> {
        CString::new(name).map_err(|_| {
            ContainmentError::EscapesRoot(std::path::PathBuf::from(
                String::from_utf8_lossy(name).into_owned(),
            ))
        })
    }

    fn io_err(err: io::Error, name: &[u8]) -> ContainmentError {
        let path = std::path::PathBuf::from(String::from_utf8_lossy(name).into_owned());
        match err.raw_os_error() {
            Some(libc::ELOOP) => ContainmentError::SymlinkRefused(path),
            Some(libc::ENOTDIR) => ContainmentError::NotADirectory(path),
            _ => ContainmentError::Io(err),
        }
    }

    /// `openat2(RESOLVE_IN_ROOT | RESOLVE_NO_SYMLINKS)` where the kernel has
    /// it, `openat(O_NOFOLLOW)` otherwise. Both refuse symlink components and
    /// keep every resolution inside the root handle.
    pub fn open_dir_at(parent: &OwnedDirFd, name: &[u8]) -> Result<OwnedDirFd, ContainmentError> {
        static NO_OPENAT2: AtomicBool = AtomicBool::new(false);
        let c = c_name(name)?;

        if !NO_OPENAT2.load(Ordering::Relaxed) {
            #[repr(C)]
            struct OpenHow {
                flags: u64,
                mode: u64,
                resolve: u64,
            }
            const RESOLVE_NO_MAGICLINKS: u64 = 0x02;
            const RESOLVE_NO_SYMLINKS: u64 = 0x04;
            const RESOLVE_IN_ROOT: u64 = 0x10;
            let how = OpenHow {
                flags: (libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64,
                mode: 0,
                resolve: RESOLVE_NO_MAGICLINKS | RESOLVE_NO_SYMLINKS | RESOLVE_IN_ROOT,
            };
            let fd = unsafe {
                libc::syscall(
                    libc::SYS_openat2,
                    parent.0.as_raw_fd(),
                    c.as_ptr(),
                    &how as *const OpenHow,
                    std::mem::size_of::<OpenHow>(),
                )
            };
            if fd >= 0 {
                return Ok(OwnedDirFd(unsafe { OwnedFd::from_raw_fd(fd as i32) }));
            }
            let err = io::Error::last_os_error();
            if err.raw_os_error() == Some(libc::ENOSYS) {
                NO_OPENAT2.store(true, Ordering::Relaxed);
            } else {
                return Err(io_err(err, name));
            }
        }

        let fd = unsafe {
            libc::openat(
                parent.0.as_raw_fd(),
                c.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(io_err(io::Error::last_os_error(), name));
        }
        Ok(OwnedDirFd(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    pub fn mkdir_at(parent: &OwnedDirFd, name: &[u8]) -> Result<(), ContainmentError> {
        let c = c_name(name)?;
        if unsafe { libc::mkdirat(parent.0.as_raw_fd(), c.as_ptr(), 0o777) } < 0 {
            return Err(io_err(io::Error::last_os_error(), name));
        }
        Ok(())
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum FileType {
        Symlink,
        Other,
    }

    pub fn lstat_at(
        parent: &OwnedDirFd,
        name: &[u8],
    ) -> Result<Option<FileType>, ContainmentError> {
        let c = c_name(name)?;
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        let rc = unsafe {
            libc::fstatat(
                parent.0.as_raw_fd(),
                c.as_ptr(),
                &mut stat,
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if rc < 0 {
            let err = io::Error::last_os_error();
            return match err.raw_os_error() {
                Some(libc::ENOENT) | Some(libc::ENOTDIR) => Ok(None),
                _ => Err(io_err(err, name)),
            };
        }
        let file_type = stat.st_mode & libc::S_IFMT;
        if file_type == libc::S_IFLNK {
            Ok(Some(FileType::Symlink))
        } else {
            Ok(Some(FileType::Other))
        }
    }

    pub fn create_temp(parent: &OwnedDirFd, name: &[u8]) -> Result<OwnedFd, ContainmentError> {
        let c = c_name(name)?;
        let fd = unsafe {
            libc::openat(
                parent.0.as_raw_fd(),
                c.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                0o666,
            )
        };
        if fd < 0 {
            return Err(io_err(io::Error::last_os_error(), name));
        }
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }

    pub fn write_and_sync(fd: OwnedFd, bytes: &[u8]) -> io::Result<()> {
        use std::io::Write;
        let mut file = std::fs::File::from(fd);
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    }

    /// Stream `source` into `fd` in fixed-size chunks, then flush it to disk.
    ///
    /// The buffer is one [`STREAM_CHUNK`] regardless of the file's size, which
    /// is what keeps the write's resident cost flat.
    pub fn write_and_sync_from_path(fd: OwnedFd, source: &std::path::Path) -> io::Result<()> {
        use std::io::{Read, Write};
        let mut input = std::fs::File::open(source)?;
        let mut file = std::fs::File::from(fd);
        let mut buf = vec![0u8; super::STREAM_CHUNK];
        loop {
            let read = input.read(&mut buf)?;
            if read == 0 {
                break;
            }
            file.write_all(&buf[..read])?;
        }
        file.sync_all()?;
        Ok(())
    }

    /// Stream `source` into `fd` chunk by chunk, then flush it to disk.
    ///
    /// A source that ends before its declared length is an error, so a
    /// truncated blob never reaches the rename. The chunk is written straight
    /// from the source's buffer: nothing larger than one chunk is resident.
    pub fn write_and_sync_from_chunks(
        fd: OwnedFd,
        source: &mut dyn super::ChunkSource,
    ) -> io::Result<()> {
        use std::io::Write;
        let expected = source.expected_len();
        let mut written: u64 = 0;
        let mut file = std::fs::File::from(fd);
        while let Some(chunk) = source.next_chunk() {
            let chunk = chunk?;
            written = written.saturating_add(chunk.len() as u64);
            file.write_all(&chunk)?;
        }
        if written != expected {
            return Err(io::Error::other(format!(
                "source ended after {written} of {expected} bytes"
            )));
        }
        file.sync_all()?;
        Ok(())
    }

    pub fn remove_at(parent: &OwnedDirFd, name: &[u8]) -> Result<(), ContainmentError> {
        let c = c_name(name)?;
        if unsafe { libc::unlinkat(parent.0.as_raw_fd(), c.as_ptr(), 0) } < 0 {
            return Err(io_err(io::Error::last_os_error(), name));
        }
        Ok(())
    }

    /// `unlinkat(AT_REMOVEDIR)` drops an empty directory entry; a symlink at
    /// the target is rejected (ENOTDIR), never followed.
    pub fn remove_dir_at(parent: &OwnedDirFd, name: &[u8]) -> Result<(), ContainmentError> {
        let c = c_name(name)?;
        if unsafe { libc::unlinkat(parent.0.as_raw_fd(), c.as_ptr(), libc::AT_REMOVEDIR) } < 0 {
            return Err(io_err(io::Error::last_os_error(), name));
        }
        Ok(())
    }

    pub fn rename_at(
        from_parent: &OwnedDirFd,
        from: &[u8],
        to_parent: &OwnedDirFd,
        to: &[u8],
    ) -> Result<(), ContainmentError> {
        let c_from = c_name(from)?;
        let c_to = c_name(to)?;
        if unsafe {
            libc::renameat(
                from_parent.0.as_raw_fd(),
                c_from.as_ptr(),
                to_parent.0.as_raw_fd(),
                c_to.as_ptr(),
            )
        } < 0
        {
            return Err(io_err(io::Error::last_os_error(), to));
        }
        Ok(())
    }

    /// `renameat2(RENAME_NOREPLACE)`: a create never replaces an entry, so a
    /// fold-collision that slipped past the sibling listing fails loudly
    /// instead of silently overwriting.
    pub fn rename_noreplace(
        from_parent: &OwnedDirFd,
        from: &[u8],
        to_parent: &OwnedDirFd,
        to: &[u8],
    ) -> Result<(), ContainmentError> {
        static NO_RENAMEAT2: AtomicBool = AtomicBool::new(false);
        if !NO_RENAMEAT2.load(Ordering::Relaxed) {
            let c_from = c_name(from)?;
            let c_to = c_name(to)?;
            const RENAME_NOREPLACE: u64 = 1;
            let rc = unsafe {
                libc::syscall(
                    libc::SYS_renameat2,
                    from_parent.0.as_raw_fd(),
                    c_from.as_ptr(),
                    to_parent.0.as_raw_fd(),
                    c_to.as_ptr(),
                    RENAME_NOREPLACE,
                )
            };
            if rc == 0 {
                return Ok(());
            }
            let err = io::Error::last_os_error();
            match err.raw_os_error() {
                Some(libc::ENOSYS) => NO_RENAMEAT2.store(true, Ordering::Relaxed),
                Some(libc::EEXIST) => {
                    return Err(ContainmentError::AlreadyExists(std::path::PathBuf::from(
                        String::from_utf8_lossy(to).into_owned(),
                    )));
                }
                _ => return Err(io_err(err, to)),
            }
        }

        if lstat_at(to_parent, to)?.is_some() {
            return Err(ContainmentError::AlreadyExists(std::path::PathBuf::from(
                String::from_utf8_lossy(to).into_owned(),
            )));
        }
        rename_at(from_parent, from, to_parent, to)
    }
}

use platform::*;

/// Path-based stand-in for targets without `openat`: it refuses symlink
/// components via metadata checks and still writes through a temporary file
/// plus rename, but it cannot bind operations to directory handles. The
/// handle-bound Windows/macOS materializer is not implemented yet.
#[cfg(not(unix))]
mod platform {
    use std::{
        io,
        path::{Path, PathBuf},
    };

    use super::ContainmentError;

    pub struct OwnedDirFd(pub PathBuf);

    impl OwnedDirFd {
        pub fn try_clone(&self) -> Result<Self, ContainmentError> {
            Ok(OwnedDirFd(self.0.clone()))
        }
    }

    pub fn open_root(path: &Path) -> io::Result<OwnedDirFd> {
        Ok(OwnedDirFd(path.to_path_buf()))
    }

    fn path_of(parent: &OwnedDirFd, name: &[u8]) -> PathBuf {
        parent.0.join(String::from_utf8_lossy(name).into_owned())
    }

    fn io_err(err: io::Error, path: PathBuf) -> ContainmentError {
        match err.kind() {
            io::ErrorKind::NotADirectory => ContainmentError::NotADirectory(path),
            _ => ContainmentError::Io(err),
        }
    }

    pub fn open_dir_at(parent: &OwnedDirFd, name: &[u8]) -> Result<OwnedDirFd, ContainmentError> {
        let path = path_of(parent, name);
        match std::fs::symlink_metadata(&path) {
            Ok(md) if md.file_type().is_symlink() => Err(ContainmentError::SymlinkRefused(path)),
            Ok(md) if md.is_dir() => Ok(OwnedDirFd(path)),
            Ok(_) => Err(ContainmentError::NotADirectory(path)),
            Err(err) => Err(io_err(err, path)),
        }
    }

    pub fn mkdir_at(parent: &OwnedDirFd, name: &[u8]) -> Result<(), ContainmentError> {
        let path = path_of(parent, name);
        std::fs::create_dir(&path).map_err(|err| io_err(err, path))
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum FileType {
        Symlink,
        Other,
    }

    pub fn lstat_at(
        parent: &OwnedDirFd,
        name: &[u8],
    ) -> Result<Option<FileType>, ContainmentError> {
        let path = path_of(parent, name);
        match std::fs::symlink_metadata(&path) {
            Ok(md) if md.file_type().is_symlink() => Ok(Some(FileType::Symlink)),
            Ok(_) => Ok(Some(FileType::Other)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(io_err(err, path)),
        }
    }

    pub fn create_temp(
        parent: &OwnedDirFd,
        name: &[u8],
    ) -> Result<std::os::fd::OwnedFd, ContainmentError> {
        let path = path_of(parent, name);
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|err| io_err(err, path))?;
        file.into()
            .map_err(|_| ContainmentError::Io(io::Error::other("temp file handle conversion")))
    }

    pub fn write_and_sync(fd: std::os::fd::OwnedFd, bytes: &[u8]) -> io::Result<()> {
        use std::io::Write;
        let mut file = std::fs::File::from(fd);
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    }

    /// Stream `source` into `fd` in fixed-size chunks, then flush it to disk.
    pub fn write_and_sync_from_path(fd: std::os::fd::OwnedFd, source: &Path) -> io::Result<()> {
        use std::io::{Read, Write};
        let mut input = std::fs::File::open(source)?;
        let mut file = std::fs::File::from(fd);
        let mut buf = vec![0u8; super::STREAM_CHUNK];
        loop {
            let read = input.read(&mut buf)?;
            if read == 0 {
                break;
            }
            file.write_all(&buf[..read])?;
        }
        file.sync_all()?;
        Ok(())
    }

    /// Stream `source` into `fd` chunk by chunk, then flush it to disk.
    pub fn write_and_sync_from_chunks(
        fd: std::os::fd::OwnedFd,
        source: &mut dyn super::ChunkSource,
    ) -> io::Result<()> {
        use std::io::Write;
        let expected = source.expected_len();
        let mut written: u64 = 0;
        let mut file = std::fs::File::from(fd);
        while let Some(chunk) = source.next_chunk() {
            let chunk = chunk?;
            written = written.saturating_add(chunk.len() as u64);
            file.write_all(&chunk)?;
        }
        if written != expected {
            return Err(io::Error::other(format!(
                "source ended after {written} of {expected} bytes"
            )));
        }
        file.sync_all()?;
        Ok(())
    }

    pub fn remove_at(parent: &OwnedDirFd, name: &[u8]) -> Result<(), ContainmentError> {
        let path = path_of(parent, name);
        std::fs::remove_file(&path).map_err(|err| io_err(err, path))
    }

    pub fn remove_dir_at(parent: &OwnedDirFd, name: &[u8]) -> Result<(), ContainmentError> {
        let path = path_of(parent, name);
        std::fs::remove_dir(&path).map_err(|err| io_err(err, path))
    }

    pub fn rename_at(
        from_parent: &OwnedDirFd,
        from: &[u8],
        to_parent: &OwnedDirFd,
        to: &[u8],
    ) -> Result<(), ContainmentError> {
        let source = path_of(from_parent, from);
        let target = path_of(to_parent, to);
        std::fs::rename(&source, &target).map_err(|err| io_err(err, target))
    }

    pub fn rename_noreplace(
        from_parent: &OwnedDirFd,
        from: &[u8],
        to_parent: &OwnedDirFd,
        to: &[u8],
    ) -> Result<(), ContainmentError> {
        let target = path_of(to_parent, to);
        if lstat_at(to_parent, to)?.is_some() {
            return Err(ContainmentError::AlreadyExists(target));
        }
        rename_at(from_parent, from, to_parent, to)
    }
}

pub(crate) fn next_temp_name() -> Vec<u8> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    format!(
        ".bl-tmp-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn rel(path: &str) -> LocalRelPath {
        LocalRelPath::parse(path.split('/').map(|s| s.as_bytes().to_vec()).collect())
            .expect("valid local path")
    }

    fn read(root: &Path, path: &str) -> Option<Vec<u8>> {
        std::fs::read(root.join(path)).ok()
    }

    /// A write whose parent chain contains a symlink is refused; nothing is
    /// created outside the root and the refusal names the symlink.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-006)
    #[test]
    fn refuses_writes_through_symlinked_parents() {
        let outside = tempfile::tempdir().expect("outside");
        let root_dir = tempfile::tempdir().expect("root");
        let root = SafeRoot::new(root_dir.path()).expect("root");
        symlink(outside.path(), root_dir.path().join("link")).expect("symlink");

        let err = root
            .write_atomic(&rel("link/x.txt"), b"payload", WriteMode::Replace)
            .expect_err("symlinked parent must be refused");
        assert!(err.is_symlink_refusal(), "got: {err}");
        assert_eq!(
            read(outside.path(), "x.txt"),
            None,
            "nothing written outside"
        );
    }

    /// An existing symlink at the target is refused too, even when it points
    /// inside the root (the story's decision: symlinks are conflicts).
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-006)
    #[test]
    fn refuses_symlink_targets_inside_and_outside_the_root() {
        let outside = tempfile::tempdir().expect("outside");
        let root_dir = tempfile::tempdir().expect("root");
        let root = SafeRoot::new(root_dir.path()).expect("root");
        std::fs::write(outside.path().join("victim"), b"original").expect("victim");
        std::fs::write(root_dir.path().join("inner"), b"inner").expect("inner");

        symlink(
            outside.path().join("victim"),
            root_dir.path().join("out-link"),
        )
        .expect("symlink");
        symlink(
            root_dir.path().join("inner"),
            root_dir.path().join("in-link"),
        )
        .expect("symlink");

        for target in ["out-link", "in-link"] {
            let err = root
                .write_atomic(&rel(target), b"payload", WriteMode::Replace)
                .expect_err("symlink target must be refused");
            assert!(err.is_symlink_refusal(), "target {target}: {err}");
        }
        assert_eq!(read(outside.path(), "victim"), Some(b"original".to_vec()));
        assert_eq!(read(root_dir.path(), "inner"), Some(b"inner".to_vec()));
    }

    /// A hardlink to a file outside the root keeps its content: the write
    /// replaces the directory entry with a fresh inode instead of modifying
    /// the shared one.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-007)
    #[test]
    fn hardlinked_outside_files_are_never_written_through() {
        let outside = tempfile::tempdir().expect("outside");
        let root_dir = tempfile::tempdir().expect("root");
        let root = SafeRoot::new(root_dir.path()).expect("root");
        let victim = outside.path().join("victim");
        std::fs::write(&victim, b"original").expect("victim");
        std::fs::hard_link(&victim, root_dir.path().join("f")).expect("hardlink");

        root.write_atomic(&rel("f"), b"updated", WriteMode::Replace)
            .expect("write");

        assert_eq!(read(outside.path(), "victim"), Some(b"original".to_vec()));
        assert_eq!(read(root_dir.path(), "f"), Some(b"updated".to_vec()));
    }

    /// Create-new semantics never replace an existing entry.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-007)
    #[test]
    fn create_new_never_replaces_an_existing_entry() {
        let root_dir = tempfile::tempdir().expect("root");
        let root = SafeRoot::new(root_dir.path()).expect("root");
        root.write_atomic(&rel("f"), b"first", WriteMode::CreateNew)
            .expect("create");
        let err = root
            .write_atomic(&rel("f"), b"second", WriteMode::CreateNew)
            .expect_err("occupied name");
        assert!(
            matches!(err, ContainmentError::AlreadyExists(_)),
            "got: {err}"
        );
        assert_eq!(read(root_dir.path(), "f"), Some(b"first".to_vec()));
    }

    /// Removal walks the parent chain handle-bound; a missing parent is a
    /// plain error and a symlinked parent is a refusal.
    ///
    /// Spec: specs/sync-reconciliation.md § "Peer Path Safety" (DOC-KEY-006)
    #[test]
    fn removal_is_handle_bound() {
        let outside = tempfile::tempdir().expect("outside");
        let root_dir = tempfile::tempdir().expect("root");
        let root = SafeRoot::new(root_dir.path()).expect("root");
        std::fs::write(outside.path().join("victim"), b"original").expect("victim");
        symlink(outside.path(), root_dir.path().join("link")).expect("symlink");

        let err = root
            .remove_file(&rel("link/victim"))
            .expect_err("symlinked parent must be refused");
        assert!(err.is_symlink_refusal(), "got: {err}");
        assert_eq!(read(outside.path(), "victim"), Some(b"original".to_vec()));

        root.write_atomic(&rel("gone"), b"x", WriteMode::Replace)
            .expect("create");
        root.remove_file(&rel("gone")).expect("remove");
        assert_eq!(read(root_dir.path(), "gone"), None);
    }
}
