use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::thread;
use std::time::Duration;

use super::seal::fill;
use super::{DATABASES, DOOMED, KEY_FILE, OTHER_FILES, TEMP, TOR_FOLDER};

/// Overwrites a file with random bytes in place. A missing file is fine.
fn shred(path: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true);
    let mut file = match options.open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            let mut permissions = fs::metadata(path)?.permissions();
            // Windows only: this clears the read-only attribute.
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            fs::set_permissions(path, permissions)?;
            options.open(path)?
        }
        Err(e) => return Err(e),
    };
    let mut noise = vec![0; file.metadata()?.len() as usize];
    fill(&mut noise)?;
    file.write_all(&noise)?;
    file.sync_all()
}

/// Creates the empty wipe marker, leaving an existing one as it is.
fn mark(path: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    options.open(path).map(drop)
}

/// A few tries, in case a scanner holds the file for a moment.
fn rename_retrying(from: &Path, to: &Path) -> io::Result<()> {
    let mut result = gone(fs::rename(from, to));
    for _ in 0..4 {
        if result.is_err() {
            thread::sleep(Duration::from_millis(50));
            result = gone(fs::rename(from, to));
        }
    }
    result
}

fn gone(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Destroys the keys first, then removes BirdNest's files and the folder if it is left empty.
///
/// `Err` means one of BirdNest's files survived or the keys could not be overwritten.
/// A folder that stays behind is not an error. `keys.wipe` stays as long as a file does,
/// so `finish_wipe` picks the job up.
pub fn wipe(dir: &Path) -> io::Result<()> {
    let doomed = dir.join(DOOMED);
    let mut unclean = Ok(());
    let mut survivor = Ok(());
    if rename_retrying(&dir.join(KEY_FILE), &doomed).is_err() {
        // The key file is overwritten where it is; the marker records the wipe.
        unclean = mark(&doomed);
    }

    // From here on every step runs; the first failure is reported at the end.
    for name in [KEY_FILE, DOOMED, TEMP] {
        let path = dir.join(name);
        if let Err(e) = shred(&path) {
            unclean = unclean.and(Err(e));
            // Deleting can still work where overwriting does not.
            if gone(fs::remove_file(&path)).is_ok() && name == DOOMED {
                survivor = survivor.and(mark(&path));
            }
        }
    }
    for name in [KEY_FILE, TEMP]
        .into_iter()
        .chain(OTHER_FILES)
        .chain(DATABASES)
    {
        survivor = survivor.and(gone(fs::remove_file(dir.join(name))));
    }
    survivor = survivor.and(gone(fs::remove_dir_all(dir.join(TOR_FOLDER))));
    // The marker goes last, and only once nothing else of ours is left.
    if survivor.is_ok() {
        survivor = gone(fs::remove_file(doomed));
        let _ = fs::remove_dir(dir);
    }
    unclean.and(survivor)
}

/// Completes a wipe that was cut short. Returns whether there was one.
pub fn finish_wipe(dir: &Path) -> io::Result<bool> {
    if !dir.join(DOOMED).try_exists()? {
        return Ok(false);
    }
    wipe(dir)?;
    Ok(true)
}
