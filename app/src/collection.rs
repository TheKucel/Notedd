//! Per-folder metadata stays outside the Markdown documents.
use notedd_core::store::{self, Note};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

fn metadata(dir: &Path) -> io::Result<PathBuf> {
    let root = dir.join(".notedd");
    match fs::create_dir(&root) {
        Err(e)
            if e.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(&root)?.is_dir() => {}
        Err(e) => return Err(e),
        Ok(()) => {}
    }
    Ok(root)
}

pub fn favorites(dir: &Path) -> HashSet<String> {
    let mut ids = HashSet::new();
    if let Ok(entries) = fs::read_dir(dir.join(".notedd")) {
        for e in entries.flatten() {
            if let Some(id) = e.file_name().to_str().and_then(|s| s.strip_suffix(".fav")) {
                ids.insert(id.to_owned());
            }
        }
    }
    ids
}

pub fn favorite(dir: &Path, note: &Note, on: bool) -> io::Result<()> {
    if note.external.is_some() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let marker = metadata(dir)?.join(format!("{}.fav", note.id));
    if on {
        store::write_new(&marker, b"")
    } else {
        fs::remove_file(marker)
    }
}

#[derive(Clone)]
pub struct Deleted {
    pub time: u64,
    pub id: String,
    pub title: String,
}

impl Deleted {
    fn folder(&self, root: &Path) -> PathBuf {
        root.join(self.time.to_string())
    }
    fn file(&self, root: &Path) -> PathBuf {
        self.folder(root).join(format!("{}.md", self.id))
    }

    pub fn restore(&self, dir: &Path) -> io::Result<Note> {
        let root = metadata(dir)?;
        let folder = self.folder(&root);
        let path = self.file(&root);
        if !fs::symlink_metadata(&folder)?.is_dir() || !fs::symlink_metadata(&path)?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let raw = fs::read_to_string(&path)?;
        let mut id = self.id.clone();
        // Exclusive creation also protects notes synced in while the menu is open.
        match store::write_new(&dir.join(format!("{id}.md")), raw.as_bytes()) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                id = format!("restored-{}", store::now_ft());
                store::write_new(&dir.join(format!("{id}.md")), raw.as_bytes())?;
            }
            result => result?,
        }
        let marker = folder.join("favorite");
        if marker.is_file() && store::write_new(&root.join(format!("{id}.fav")), b"").is_ok() {
            let _ = fs::remove_file(marker);
        }
        if fs::read(&path).is_ok_and(|v| v == raw.as_bytes()) {
            let _ = fs::remove_file(path);
            let _ = fs::remove_dir(folder);
        }
        Ok(Note::from_markdown(id, &raw, store::now_ft()))
    }
}

pub fn archive(dir: &Path, note: &Note) -> io::Result<Deleted> {
    if note.external.is_some()
        || !note.persisted()
        || !note.current(dir)
        || !fs::symlink_metadata(note.path(dir))?.is_file()
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let root = metadata(dir)?;
    let item = Deleted {
        time: store::now_ft(),
        id: note.id.clone(),
        title: note.title().into(),
    };
    let folder = item.folder(&root);
    fs::create_dir(&folder)?;
    if let Err(e) = fs::rename(note.path(dir), item.file(&root)) {
        let _ = fs::remove_dir(folder);
        return Err(e);
    }
    let marker = root.join(format!("{}.fav", note.id));
    if fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() == 0) {
        let _ = fs::rename(marker, folder.join("favorite"));
    }
    Ok(item)
}

pub fn deleted(dir: &Path) -> io::Result<Vec<Deleted>> {
    let mut items = Vec::new();
    for entry in fs::read_dir(metadata(dir)?)? {
        let entry = entry?;
        let Ok(time) = entry.file_name().to_string_lossy().parse::<u64>() else {
            continue;
        };
        if !entry.file_type()?.is_dir() {
            continue;
        }
        for note in store::load(&entry.path()) {
            items.push(Deleted {
                time,
                title: note.title().into(),
                id: note.id,
            });
        }
    }
    items.sort_unstable_by_key(|d| std::cmp::Reverse(d.time));
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_survives_restart_and_restore_never_clobbers() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let raw = "---\ncolor: red\n---\nТекст\r\n";
        fs::write(dir.join("a.md"), raw).unwrap();
        let note = store::load(dir).pop().unwrap();
        favorite(dir, &note, true).unwrap();
        archive(dir, &note).unwrap();
        assert!(store::load(dir).is_empty());
        fs::write(dir.join("a.md"), "other").unwrap();
        let restored = deleted(dir).unwrap()[0].restore(dir).unwrap();
        assert_eq!(fs::read_to_string(restored.path(dir)).unwrap(), raw);
        assert_eq!(fs::read_to_string(dir.join("a.md")).unwrap(), "other");
        assert!(deleted(dir).unwrap().is_empty());
        assert_eq!(favorites(dir), HashSet::from([restored.id]));
    }

    #[test]
    fn folder_move_keeps_favorites_and_trash() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = (d.path().join("a"), d.path().join("b"));
        fs::create_dir(&a).unwrap();
        fs::write(a.join("test.md"), "one").unwrap();
        let note = store::load(&a).pop().unwrap();
        favorite(&a, &note, true).unwrap();
        archive(&a, &note).unwrap();
        store::move_notes(&a, &b, || Ok(())).unwrap();
        let restored = deleted(&b).unwrap()[0].restore(&b).unwrap();
        assert!(favorites(&b).contains(&restored.id));
        favorite(&b, &restored, false).unwrap();
        assert!(favorites(&b).is_empty());
    }

    #[test]
    fn refuses_changed_and_external_files() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let path = dir.join("a.md");
        fs::write(&path, "old").unwrap();
        let note = store::load(dir).pop().unwrap();
        fs::write(&path, "new").unwrap();
        assert!(archive(dir, &note).is_err());
        let external = store::open_markdown(&dir.join("other"), &path).unwrap();
        assert!(archive(dir, &external).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "new");
    }
}
