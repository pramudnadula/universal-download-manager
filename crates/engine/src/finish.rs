use crate::EngineError;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use udm_core::names::numbered;

/// Gives a complete download its final name. Never replaces an existing file:
/// the next free name is used instead.
pub fn finish(part_file: &Path, folder: &Path, name: &str) -> Result<PathBuf, EngineError> {
    for n in 0..10_000 {
        let target = folder.join(numbered(name, n));
        match claim(part_file, &target) {
            Ok(()) => {
                #[cfg(unix)]
                fs::File::open(folder)?.sync_all()?;
                return Ok(target);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists).into())
}

fn claim(from: &Path, to: &Path) -> io::Result<()> {
    // Creating a second link fails if the name is taken, in one atomic step.
    match fs::hard_link(from, to) {
        Ok(()) => fs::remove_file(from),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
        Err(_) if !from.exists() => Err(io::ErrorKind::NotFound.into()),
        Err(_) => {
            // Some drives have no links. Reserve the name, then replace our own
            // empty file.
            fs::OpenOptions::new().write(true).create_new(true).open(to)?;
            fs::rename(from, to).inspect_err(|_| {
                let _ = fs::remove_file(to);
            })
        }
    }
}

pub fn sha256_file(path: &Path) -> io::Result<[u8; 32]> {
    let mut h = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut block = vec![0; 1 << 20];
    loop {
        match file.read(&mut block)? {
            0 => break,
            n => h.update(&block[..n]),
        }
    }
    Ok(h.finalize().into())
}
