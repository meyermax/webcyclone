//! Apply Patch… (G42, GT-67, docs/decisions/0196): the files of a patch with a flag each, in the place of the changes in the
//! window Commit until the person presses Apply or Cancel, as the files of a rollback. How many directories the names of the
//! patch have before the ones of the repository is found out by the files that are there, and the person can say another
//! number.

use std::{
    collections::{BTreeSet, HashSet},
    sync::Arc,
};

use webcyclone_plugin_api::errors::ApiError;

use super::parse::{PatchKind, PatchedFile, strip_for};
use crate::{
    Git,
    commit::Commit,
    diff::{DiffKey, texts::Given},
    run::{Access, GitRun},
};

/// The files of a patch, and what the person chose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applying {
    files: Arc<Vec<PatchedFile>>,
    /// The files of the repository, with the untracked ones.
    known: Arc<HashSet<String>>,
    left_out: BTreeSet<usize>,
    cursor: usize,
    strip: usize,
    reversed: bool,
}

impl Applying {
    pub fn of(files: Vec<PatchedFile>, known: HashSet<String>) -> Self {
        Self {
            strip: strip_for(&files, &|path| known.contains(path)),
            files: Arc::new(files),
            known: Arc::new(known),
            ..Self::default()
        }
    }

    pub fn files(&self) -> &[PatchedFile] {
        &self.files
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn strip(&self) -> usize {
        self.strip
    }

    pub fn is_reversed(&self) -> bool {
        self.reversed
    }

    pub fn is_chosen(&self, index: usize) -> bool {
        !self.left_out.contains(&index)
    }

    pub fn chosen(&self) -> impl Iterator<Item = &PatchedFile> {
        let files = self.files.iter().enumerate();
        let chosen = files.filter(|(index, _)| self.is_chosen(*index));
        chosen.map(|(_, file)| file)
    }

    /// The name of a file as the person reads it.
    pub fn path(&self, index: usize) -> &str {
        let file = self.files.get(index);
        file.map_or("", |file| file.path(self.strip, self.reversed))
    }

    pub fn kind(&self, index: usize) -> PatchKind {
        let kind = self.files.get(index).map(PatchedFile::kind);
        match (kind.unwrap_or(PatchKind::Modified), self.reversed) {
            (PatchKind::Added, true) => PatchKind::Deleted,
            (PatchKind::Deleted, true) => PatchKind::Added,
            (kind, _) => kind,
        }
    }

    /// Whether the file is where the patch wants it: there before it, or not there yet.
    pub fn fits(&self, index: usize) -> bool {
        let Some(file) = self.files.get(index) else {
            return false;
        };
        match file.paths(self.strip, self.reversed) {
            (Some(before), _) => self.known.contains(before),
            (None, Some(after)) => !self.known.contains(after),
            (None, None) => false,
        }
    }

    pub fn toggle(&mut self, index: usize) {
        if index < self.files.len() && !self.left_out.remove(&index) {
            self.left_out.insert(index);
        }
    }

    /// All of them, or none when all are chosen.
    pub fn toggle_all(&mut self) {
        self.left_out = match self.left_out.is_empty() {
            true => (0..self.files.len()).collect(),
            false => BTreeSet::new(),
        };
    }

    pub fn go_to(&mut self, index: usize) {
        self.cursor = index.min(self.files.len().saturating_sub(1));
    }

    pub fn toggle_reversed(&mut self) {
        self.reversed = !self.reversed;
    }

    /// One directory more or less is left out of the names, as long as every file keeps one.
    pub fn strip_more(&mut self) {
        let names = self.files.iter().flat_map(|file| [&file.old, &file.new]);
        let deepest = names.flatten().map(|name| name.matches('/').count()).min();
        self.strip = (self.strip + 1).min(deepest.unwrap_or(0));
    }

    pub fn strip_less(&mut self) {
        self.strip = self.strip.saturating_sub(1);
    }
}

impl Commit {
    /// The files of a patch are to be chosen in the window; `None` ends it.
    pub fn set_patch(&self, patch: Option<Applying>) {
        let mut state = self.lock();
        if state.patch != patch {
            // One choice at a time.
            state.rollback = None;
            state.patch = patch;
            self.changed(state);
        }
    }

    /// Changes what is chosen, while it is chosen.
    pub fn change_the_patch(&self, change: impl FnOnce(&mut Applying)) {
        let mut state = self.lock();
        if let Some(patch) = &mut state.patch {
            change(patch);
            self.changed(state);
        }
    }
}

impl Git {
    /// The files of the repository that are there, by their paths in it.
    pub(super) async fn known_files(&self) -> HashSet<String> {
        let Some(target) = self.target() else {
            return HashSet::new();
        };
        let list = ["ls-files", "-z", "-c", "-o", "--exclude-standard"];
        let listed = self.queue.run(&target, GitRun::new(Access::Read, list));
        let Ok(listed) = listed.await else {
            return HashSet::new();
        };
        let paths = listed.stdout.split(|byte| *byte == 0);
        let paths = paths.filter(|path| !path.is_empty());
        paths
            .map(|path| String::from_utf8_lossy(path).into_owned())
            .collect()
    }

    /// The difference that the patch would make in the selected file: git makes it in an index of our own, from the text the
    /// documents have.
    pub(super) async fn preview_a_patched_file(&self) -> Result<(), ApiError> {
        let Some(applying) = self.commit.lock().patch.clone() else {
            return Ok(());
        };
        let Some(file) = applying.files().get(applying.cursor()) else {
            return Ok(());
        };
        let (before, after) = file.paths(applying.strip(), applying.is_reversed());
        let location = self.location();
        // As the documents name it: a file of the repository out of the project by its whole path.
        let document = |path: &str| {
            let location = location.as_ref()?;
            let whole = || location.workdir.join(path).to_string_lossy().into_owned();
            Some(location.in_project(path).unwrap_or_else(whole))
        };
        let documents = &self.host.documents;
        let old = match before.and_then(document) {
            Some(document) => documents.read(document).await.map(Some),
            None => Ok(None),
        };
        let made = match old {
            Ok(old) => {
                let made = self.patched(&applying, file, old.as_deref()).await;
                made.map(|new| (old.unwrap_or_default(), new))
            }
            Err(error) => Err(error.message),
        };
        let (old, new) = match made {
            Ok(made) => made,
            Err(why) => {
                let told = crate::operations::Told::new("git.patch-does-not-fit");
                self.tell(told.with("git", why));
                return Ok(());
            }
        };
        let path = applying.path(applying.cursor());
        // The titles are names: a plugin has its texts in its views only.
        let key = DiffKey::texts(path, format!("{path}.patch"));
        let given = Given {
            old: old.into(),
            new: Some(new.into()),
            language: documents.language_of(after.or(before).unwrap_or_default().to_owned()),
        };
        self.texts.keep(key.clone(), given, &self.diff_tabs);
        self.changes.file(&key.path);
        self.open_diff(&key, true)
    }
}
