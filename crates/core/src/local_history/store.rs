//! The file of a history (U18, docs/decisions/0193): what happened to the files of a project, and their texts, one after
//! another. It is only written at the end, so a crash loses the last line at most; what is too old or too much goes when
//! the file is written anew ([`Store::shorten`]).
//!
//! A line is an object of JSON; the bytes of a text follow its line.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{self, BufRead as _, BufReader, Read as _, Seek as _, SeekFrom, Write as _},
    path::{Path, PathBuf},
};

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::writes;

/// Milliseconds since 1970.
pub type Moment = u64;
const DAY: Moment = 24 * 60 * 60 * 1000;

const FILE: &str = "history";
const PARTIAL: &str = "history.partial";
const LOCK: &str = "lock";
/// The first line of the file.
const VERSION: &str = "{\"local-history\":1}\n";

/// A text by what is in it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TextId([u8; 16]);

impl TextId {
    pub fn of(bytes: &[u8]) -> Self {
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        let mut id = [0; 16];
        id.copy_from_slice(&digest[..16]);
        Self(id)
    }

    /// As the file and the rows of the window write it.
    pub fn read(text: &str) -> Option<Self> {
        let number = (text.len() == 32).then(|| u128::from_str_radix(text, 16).ok());
        Some(Self(number??.to_be_bytes()))
    }
}

impl std::fmt::Display for TextId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:032x}", u128::from_be_bytes(self.0))
    }
}

impl std::fmt::Debug for TextId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self}")
    }
}

/// What a file was at a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Was {
    Absent,
    /// There, but its text is not kept: it is too big, or there was no room.
    NotKept,
    Text(TextId),
}

impl Was {
    fn written(self) -> Value {
        match self {
            Self::Absent => Value::Null,
            Self::NotKept => "".into(),
            Self::Text(id) => id.to_string().into(),
        }
    }

    fn read(value: &Value) -> Option<Self> {
        match value {
            Value::Null => Some(Self::Absent),
            Value::String(text) if text.is_empty() => Some(Self::NotKept),
            Value::String(text) => TextId::read(text).map(Self::Text),
            _ => None,
        }
    }

    pub fn text(self) -> Option<TextId> {
        match self {
            Self::Text(id) => Some(id),
            Self::Absent | Self::NotKept => None,
        }
    }
}

/// What happened to a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub before: Was,
    pub after: Was,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Files {
        changes: Vec<Change>,
        /// Nobody looked: it was found when the project opened.
        while_closed: bool,
    },
    /// A name that the person gave to a moment.
    Label(String),
    /// The person sent a message to an agent, whose work is what changed since (L37): how the message begins.
    Turn(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// Later ones have bigger numbers; the same for as long as the record is there.
    pub number: u64,
    pub at: Moment,
    pub what: What,
}

/// A file as it was seen last: it is read again only when its length or its time is another one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Known {
    pub was: Was,
    pub length: u64,
    /// Nanoseconds since 1970.
    pub modified: u64,
}

/// Where a text is in the file.
#[derive(Clone, Copy, Debug)]
struct Place {
    at: u64,
    /// As it is there: compressed.
    bytes: u32,
}

/// How much is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// So many last days with changes.
    pub days: u32,
    /// The size of the file.
    pub bytes: u64,
}

pub struct Store {
    directory: PathBuf,
    file: fs::File,
    /// Where the next line goes: what is after it is of a write that failed.
    end: u64,
    texts: HashMap<TextId, Place>,
    known: BTreeMap<String, Known>,
    records: Vec<Record>,
    next: u64,
    /// Another process does not write the same file.
    _lock: fs::File,
}

/// Why there is no store.
#[derive(Debug)]
pub enum NoStore {
    /// Another process has it.
    Taken,
    Failed(io::Error),
}

impl From<io::Error> for NoStore {
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

/// A file only the person can read.
fn private(path: &Path, empties: bool) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true).truncate(empties);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    writes::open(options.create(true).write(true), path)
}

fn line(value: &Value) -> Vec<u8> {
    let mut line = value.to_string().into_bytes();
    line.push(b'\n');
    line
}

fn line_of_a_known(path: &str, known: &Known) -> Vec<u8> {
    let was = known.was.written();
    line(&json!({ "known": [path, was, known.length, known.modified] }))
}

fn line_of_a_record(record: &Record) -> Vec<u8> {
    let at = record.at;
    line(&match &record.what {
        What::Files {
            changes,
            while_closed,
        } => {
            let changes = changes.iter().map(|change| {
                let (before, after) = (change.before.written(), change.after.written());
                json!([change.path, before, after])
            });
            json!({ "at": at, "closed": while_closed, "files": changes.collect::<Vec<_>>() })
        }
        What::Label(name) => json!({ "at": at, "label": name }),
        What::Turn(words) => json!({ "at": at, "turn": words }),
    })
}

impl Store {
    /// Opens the history in a directory of its own, which is made; what cannot be read of it is left out.
    pub fn open(directory: &Path) -> Result<Self, NoStore> {
        writes::create_dir_all(directory, Some(0o700))?;
        let lock = private(&directory.join(LOCK), false)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => return Err(NoStore::Taken),
            Err(fs::TryLockError::Error(error)) => return Err(error.into()),
        }
        let mut store = Self {
            directory: directory.to_owned(),
            file: private(&directory.join(FILE), false)?,
            end: 0,
            texts: HashMap::new(),
            known: BTreeMap::new(),
            records: Vec::new(),
            next: 0,
            _lock: lock,
        };
        store.read()?;
        if store.end == 0 {
            store.append(VERSION.as_bytes())?;
        }
        Ok(store)
    }

    /// Reads the lines up to the first one that is not whole.
    fn read(&mut self) -> io::Result<()> {
        let length = self.file.metadata()?.len();
        let mut reader = BufReader::with_capacity(1 << 16, self.file.try_clone()?);
        reader.seek(SeekFrom::Start(0))?;
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line)? > 0 {
            let is_first = self.end == 0;
            let after = self.end + line.len() as u64;
            let is_whole = line.last() == Some(&b'\n');
            if !is_whole || is_first && line != VERSION.as_bytes() {
                break;
            }
            if !is_first {
                let Ok(value) = serde_json::from_slice::<Value>(&line) else {
                    break;
                };
                match self.take(&value, after) {
                    Some(bytes) if after + bytes <= length => {
                        reader.seek_relative(bytes as i64)?;
                        self.end = after + bytes;
                    }
                    _ => break,
                }
            } else {
                self.end = after;
            }
            line.clear();
        }
        Ok(())
    }

    /// Takes a line; how many bytes of a text come after it. `None`: it says nothing that is known.
    fn take(&mut self, line: &Value, after: u64) -> Option<u64> {
        if let Some(id) = line.get("text") {
            let id = TextId::read(id.as_str()?)?;
            let bytes = u32::try_from(line.get("bytes")?.as_u64()?).ok()?;
            self.texts.insert(id, Place { at: after, bytes });
            return Some(bytes.into());
        }
        if let Some(known) = line.get("known") {
            let known = known.as_array()?;
            let [path, was, length, modified] = known.as_slice() else {
                return None;
            };
            let known = Known {
                was: Was::read(was)?,
                length: length.as_u64()?,
                modified: modified.as_u64()?,
            };
            self.keep_known(path.as_str()?, known);
            return Some(0);
        }
        let at = line.get("at")?.as_u64()?;
        let what = match (line.get("label").or(line.get("turn")), line.get("files")) {
            (Some(name), _) => {
                let name = name.as_str()?.to_owned();
                match line.get("turn") {
                    Some(_) => What::Turn(name),
                    None => What::Label(name),
                }
            }
            (None, Some(changes)) => {
                let changes = changes.as_array()?.iter().map(|change| {
                    let [path, before, after] = change.as_array()?.as_slice() else {
                        return None;
                    };
                    Some(Change {
                        path: path.as_str()?.to_owned(),
                        before: Was::read(before)?,
                        after: Was::read(after)?,
                    })
                });
                What::Files {
                    changes: changes.collect::<Option<_>>()?,
                    while_closed: line.get("closed")?.as_bool()?,
                }
            }
            (None, None) => return None,
        };
        self.keep_record(at, what);
        Some(0)
    }

    fn keep_known(&mut self, path: &str, known: Known) {
        match known.was {
            Was::Absent => drop(self.known.remove(path)),
            _ => drop(self.known.insert(path.to_owned(), known)),
        }
    }

    fn keep_record(&mut self, at: Moment, what: What) {
        let number = self.next;
        self.next += 1;
        self.records.push(Record { number, at, what });
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        let written = self
            .file
            .seek(SeekFrom::Start(self.end))
            .and_then(|_| self.file.write_all(bytes));
        match written {
            Ok(()) => {
                self.end += bytes.len() as u64;
                Ok(())
            }
            Err(error) => {
                // A part of a line would hide what comes after it.
                let _ = self.file.set_len(self.end);
                Err(error)
            }
        }
    }

    /// Keeps a text, if it is not there already.
    pub fn put(&mut self, text: &[u8]) -> io::Result<TextId> {
        let id = TextId::of(text);
        if self.texts.contains_key(&id) {
            return Ok(id);
        }
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(text)?;
        let compressed = encoder.finish()?;
        let mut line = line(&json!({ "text": id.to_string(), "bytes": compressed.len() }));
        let at = self.end + line.len() as u64;
        line.extend_from_slice(&compressed);
        self.append(&line)?;
        let bytes = u32::try_from(compressed.len()).map_err(io::Error::other)?;
        self.texts.insert(id, Place { at, bytes });
        Ok(id)
    }

    pub fn text(&mut self, id: TextId) -> io::Result<Vec<u8>> {
        let place = self.texts.get(&id).copied();
        let place = place.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        self.file.seek(SeekFrom::Start(place.at))?;
        let compressed = (&self.file).take(place.bytes.into());
        let mut text = Vec::new();
        DeflateDecoder::new(compressed).read_to_end(&mut text)?;
        match TextId::of(&text) == id {
            true => Ok(text),
            false => Err(io::Error::from(io::ErrorKind::InvalidData)),
        }
    }

    /// How long the file is.
    pub fn size(&self) -> u64 {
        self.end
    }

    pub fn known(&self) -> &BTreeMap<String, Known> {
        &self.known
    }

    /// The oldest first.
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    /// What a file is now, with nothing to tell of it.
    pub fn know(&mut self, path: &str, known: Known) -> io::Result<()> {
        self.append(&line_of_a_known(path, &known))?;
        self.keep_known(path, known);
        Ok(())
    }

    pub fn add(&mut self, at: Moment, what: What) -> io::Result<()> {
        let record = Record {
            number: self.next,
            at,
            what,
        };
        self.append(&line_of_a_record(&record))?;
        self.keep_record(record.at, record.what);
        Ok(())
    }

    /// Drops everything about these files; [`Store::shorten`] takes it off the disk.
    pub fn forget(&mut self, is_left_out: impl Fn(&str) -> bool) {
        self.known.retain(|path, _| !is_left_out(path));
        for record in &mut self.records {
            if let What::Files { changes, .. } = &mut record.what {
                changes.retain(|change| !is_left_out(&change.path));
            }
        }
        self.drop_the_empty();
    }

    fn drop_the_empty(&mut self) {
        self.records.retain(
            |record| !matches!(&record.what, What::Files { changes, .. } if changes.is_empty()),
        );
    }

    /// Whether there is more than the limits allow.
    pub fn is_too_much(&self, limits: Limits) -> bool {
        self.end > limits.bytes || self.first_to_keep(limits.days) > 0
    }

    /// The first record of the last `days` days on which something happened: a week without work takes nothing away.
    fn first_to_keep(&self, days: u32) -> usize {
        let mut seen = BTreeSet::new();
        let mut first = self.records.len();
        for (index, record) in self.records.iter().enumerate().rev() {
            seen.insert(record.at / DAY);
            if seen.len() > days as usize {
                break;
            }
            first = index;
        }
        first
    }

    /// Writes the file anew without what is too old, then without the oldest records until a fifth of the room is free,
    /// so that it does not happen after every change. A text goes with the last record that has it.
    pub fn shorten(&mut self, limits: Limits) -> io::Result<()> {
        let first = self.first_to_keep(limits.days);
        self.records.drain(..first);
        let room = limits.bytes / 5 * 4;
        // How many times a text is needed, and how much all that is needed takes.
        let mut needed: HashMap<TextId, usize> = HashMap::new();
        let mut size = VERSION.len() as u64;
        let mut need = |was: Was, size: &mut u64| {
            if let Some((id, place)) = was.text().and_then(|id| Some((id, self.texts.get(&id)?))) {
                let times = needed.entry(id).or_default();
                *times += 1;
                if *times == 1 {
                    *size += u64::from(place.bytes) + LINE_OF_A_TEXT;
                }
            }
        };
        for (path, known) in &self.known {
            size += line_of_a_known(path, known).len() as u64;
            need(known.was, &mut size);
        }
        for record in &self.records {
            size += line_of_a_record(record).len() as u64;
            for was in texts_of(record) {
                need(was, &mut size);
            }
        }
        let mut dropped = 0;
        while size > room && dropped < self.records.len() {
            let record = &self.records[dropped];
            size -= line_of_a_record(record).len() as u64;
            for id in texts_of(record).filter_map(Was::text) {
                let Some(times) = needed.get_mut(&id) else {
                    continue;
                };
                *times -= 1;
                if *times == 0 {
                    needed.remove(&id);
                    size -= u64::from(self.texts[&id].bytes) + LINE_OF_A_TEXT;
                }
            }
            dropped += 1;
        }
        self.records.drain(..dropped);
        self.write_anew(&needed)
    }

    fn write_anew(&mut self, needed: &HashMap<TextId, usize>) -> io::Result<()> {
        let partial = self.directory.join(PARTIAL);
        let written = self.copy_into(&partial, needed);
        match written {
            Ok((file, end, texts)) => {
                writes::rename(&partial, &self.directory.join(FILE))?;
                (self.file, self.end, self.texts) = (file, end, texts);
                Ok(())
            }
            Err(error) => {
                let _ = fs::remove_file(&partial);
                Err(error)
            }
        }
    }

    fn copy_into(
        &mut self,
        partial: &Path,
        needed: &HashMap<TextId, usize>,
    ) -> io::Result<(fs::File, u64, HashMap<TextId, Place>)> {
        let mut file = private(partial, true)?;
        let mut out = io::BufWriter::with_capacity(1 << 16, &mut file);
        out.write_all(VERSION.as_bytes())?;
        let mut end = VERSION.len() as u64;
        let mut texts = HashMap::with_capacity(needed.len());
        // In their order in the file: it is read from the beginning to the end.
        let mut old: Vec<_> = needed
            .keys()
            .filter_map(|id| Some((*id, *self.texts.get(id)?)))
            .collect();
        old.sort_unstable_by_key(|(_, place)| place.at);
        for (id, place) in old {
            let line = line(&json!({ "text": id.to_string(), "bytes": place.bytes }));
            out.write_all(&line)?;
            self.file.seek(SeekFrom::Start(place.at))?;
            let copied = io::copy(&mut (&self.file).take(place.bytes.into()), &mut out)?;
            if copied != u64::from(place.bytes) {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let at = end + line.len() as u64;
            texts.insert(id, Place { at, ..place });
            end = at + copied;
        }
        let known = self.known.iter();
        let known = known.map(|(path, known)| line_of_a_known(path, known));
        for line in known.chain(self.records.iter().map(line_of_a_record)) {
            out.write_all(&line)?;
            end += line.len() as u64;
        }
        out.flush()?;
        drop(out);
        file.sync_all()?;
        Ok((file, end, texts))
    }

    /// Everything goes, what the files are now too.
    pub fn clear(&mut self) -> io::Result<()> {
        self.known.clear();
        self.records.clear();
        self.write_anew(&HashMap::new())
    }
}

/// About so long is the line before the bytes of a text.
const LINE_OF_A_TEXT: u64 = 60;

fn texts_of(record: &Record) -> impl Iterator<Item = Was> {
    let changes = match &record.what {
        What::Files { changes, .. } => changes.as_slice(),
        What::Label(_) | What::Turn(_) => &[],
    };
    changes
        .iter()
        .flat_map(|change| [change.before, change.after])
}

/// Removes the histories below `all` that nobody wrote to for `days` days: their projects are gone or forgotten. One that
/// a process has open stays.
pub fn sweep(all: &Path, days: u32) {
    let old = std::time::Duration::from_secs(u64::from(days) * 24 * 60 * 60);
    let Ok(entries) = fs::read_dir(all) else {
        return;
    };
    for directory in entries.flatten().map(|entry| entry.path()) {
        let changed = fs::metadata(directory.join(FILE)).and_then(|it| it.modified());
        let age = changed.ok().and_then(|changed| changed.elapsed().ok());
        if !age.is_some_and(|age| age > old) {
            continue;
        }
        let lock = private(&directory.join(LOCK), false);
        let Ok(lock) = lock else {
            continue;
        };
        if lock.try_lock().is_ok() {
            // By their names: nothing else that may be there is touched.
            for name in [FILE, PARTIAL, LOCK] {
                let _ = fs::remove_file(directory.join(name));
            }
            let _ = fs::remove_dir(&directory);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        days: 5,
        bytes: 1 << 20,
    };

    fn change(path: &str, before: Was, after: Was) -> What {
        What::Files {
            changes: vec![Change {
                path: path.into(),
                before,
                after,
            }],
            while_closed: false,
        }
    }

    fn known(was: Was) -> Known {
        Known {
            was,
            length: 3,
            modified: 1_766_000_000_123_456_789,
        }
    }

    /// A text that does not get shorter.
    fn noise(seed: u8, length: usize) -> Vec<u8> {
        let mut text = Vec::new();
        let mut block: [u8; 32] = Sha256::digest([seed]).into();
        while text.len() < length {
            text.extend_from_slice(&block);
            block = Sha256::digest(block).into();
        }
        text.truncate(length);
        text
    }

    /// UI-159: the next run knows everything the last one did.
    #[test]
    fn u18_ui159_a_history_is_read_again() {
        let directory = tempfile::tempdir().unwrap();
        let place = directory.path().join("deep/of-a-project");
        let mut store = Store::open(&place).unwrap();
        let old = store.put(b"old\n").unwrap();
        let new = store.put("новый\n".as_bytes()).unwrap();
        assert_eq!(store.put(b"old\n").unwrap(), old);
        store.know("src/a \"b\".ts", known(Was::Text(new))).unwrap();
        store.know("big.bin", known(Was::NotKept)).unwrap();
        store.know("gone.ts", known(Was::Text(old))).unwrap();
        store.know("gone.ts", known(Was::Absent)).unwrap();
        let what = change("src/a \"b\".ts", Was::Text(old), Was::Text(new));
        store.add(7, what).unwrap();
        store
            .add(9, What::Label("before the merge".into()))
            .unwrap();
        store.add(10, What::Turn("Fix the sum".into())).unwrap();
        let (records, files) = (store.records().to_vec(), store.known().clone());
        assert_eq!(files.len(), 2);
        drop(store);

        let mut store = Store::open(&place).unwrap();
        assert_eq!(store.records(), records);
        assert_eq!(*store.known(), files);
        assert_eq!(store.text(old).unwrap(), b"old\n");
        assert_eq!(store.text(new).unwrap(), "новый\n".as_bytes());
        let error = store.text(TextId::of(b"never")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    /// Nobody but the person reads it, and one process at a time has it.
    #[cfg(unix)]
    #[test]
    fn u18_ui159_a_history_is_of_the_person_and_of_one_process() {
        use std::os::unix::fs::PermissionsExt as _;
        let directory = tempfile::tempdir().unwrap();
        let place = directory.path().join("histories/one");
        let mut store = Store::open(&place).unwrap();
        store.shorten(LIMITS).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&place), 0o700);
        assert_eq!(mode(place.parent().unwrap()), 0o700);
        assert_eq!(mode(&place.join(FILE)), 0o600);
        assert!(matches!(Store::open(&place), Err(NoStore::Taken)));
        drop(store);
        assert!(Store::open(&place).is_ok());
    }

    /// A write that a crash cut is dropped with what came after it, and the next ones are read.
    #[test]
    fn u18_ui159_a_torn_end_is_left_out() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(directory.path()).unwrap();
        store.add(1, What::Label("one".into())).unwrap();
        let whole = store.size();
        store.put(&noise(1, 300)).unwrap();
        store.add(2, What::Label("two".into())).unwrap();
        drop(store);
        let file = directory.path().join(FILE);
        let bytes = fs::read(&file).unwrap();
        // In the line of the text, in its bytes, in the last line.
        for cut in [whole + 10, whole + 100, bytes.len() as u64 - 4] {
            fs::write(&file, &bytes[..cut as usize]).unwrap();
            let mut store = Store::open(directory.path()).unwrap();
            assert_eq!(store.records().len(), 1, "{cut}");
            store.add(3, What::Label("three".into())).unwrap();
            drop(store);
            let store = Store::open(directory.path()).unwrap();
            assert_eq!(store.records().len(), 2, "{cut}");
            assert_eq!(store.records()[1].at, 3);
        }
        // Another version is begun anew.
        fs::write(&file, "{\"local-history\":2}\n{\"at\":1,\"label\":\"x\"}\n").unwrap();
        assert_eq!(Store::open(directory.path()).unwrap().records(), []);
    }

    /// The last days with changes stay, whatever the days between them; a text goes with its last record.
    #[test]
    fn u18_ui159_what_is_too_old_goes() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(directory.path()).unwrap();
        let texts: Vec<TextId> = (0..8).map(|n| store.put(&noise(n, 100)).unwrap()).collect();
        // Two records on the first day, then a day each, with a month between the last two.
        for (day, n) in [(0, 0), (0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (34, 6)] {
            let what = change("a", Was::Text(texts[n]), Was::Text(texts[n + 1]));
            store.add(day * DAY + n as u64, what).unwrap();
        }
        assert!(store.is_too_much(LIMITS));
        assert!(!store.is_too_much(Limits { days: 6, ..LIMITS }));
        store.know("a", known(Was::Text(texts[0]))).unwrap();
        store.shorten(LIMITS).unwrap();
        assert!(!store.is_too_much(LIMITS));
        let days: Vec<_> = store.records().iter().map(|it| it.at / DAY).collect();
        assert_eq!(days, [1, 2, 3, 4, 34]);
        assert!(store.text(texts[0]).is_ok(), "the file is it now");
        assert!(store.text(texts[1]).is_err());
        for id in &texts[2..] {
            assert!(store.text(*id).is_ok());
        }
        let records = store.records().to_vec();
        drop(store);
        let again = Store::open(directory.path()).unwrap();
        let same = |a: &Record, b: &Record| (a.at, &a.what) == (b.at, &b.what);
        assert!(
            again
                .records()
                .iter()
                .zip(&records)
                .all(|(a, b)| same(a, b))
        );
        assert_eq!(again.records().len(), records.len());
    }

    /// The oldest go until there is some room, but not what the files are now.
    #[test]
    fn u18_ui159_what_is_too_much_goes() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(directory.path()).unwrap();
        let limits = Limits {
            bytes: 10_000,
            ..LIMITS
        };
        let mut before = Was::Absent;
        for n in 0..12 {
            let after = Was::Text(store.put(&noise(n, 1000)).unwrap());
            store.add(n.into(), change("a", before, after)).unwrap();
            before = after;
        }
        store.know("a", known(before)).unwrap();
        assert!(store.is_too_much(limits));
        store.shorten(limits).unwrap();
        assert!(store.size() <= 8_000, "{}", store.size());
        let left: Vec<_> = store.records().iter().map(|it| it.at).collect();
        assert_eq!(left, [7, 8, 9, 10, 11]);
        let texts: Vec<_> = store.records().iter().flat_map(texts_of).collect();
        for id in texts.into_iter().filter_map(Was::text) {
            assert!(store.text(id).is_ok());
        }
        store
            .shorten(Limits {
                bytes: 10,
                ..LIMITS
            })
            .unwrap();
        assert_eq!(store.records(), []);
        assert!(store.text(before.text().unwrap()).is_ok());
    }

    /// Nothing of a file that is not to be kept stays on the disk.
    #[test]
    fn u18_ui159_a_file_is_forgotten() {
        let directory = tempfile::tempdir().unwrap();
        let mut store = Store::open(directory.path()).unwrap();
        let secret = noise(1, 200);
        let id = Was::Text(store.put(&secret).unwrap());
        store.know("key.pem", known(id)).unwrap();
        store.add(1, change("key.pem", Was::Absent, id)).unwrap();
        store
            .add(2, change("a.ts", Was::Absent, Was::NotKept))
            .unwrap();
        store.forget(|path| path == "key.pem");
        store.shorten(LIMITS).unwrap();
        assert_eq!(store.records().len(), 1);
        assert!(store.known().is_empty());
        let bytes = fs::read(directory.path().join(FILE)).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("key.pem") && !text.contains(&id.text().unwrap().to_string()));

        store.clear().unwrap();
        assert_eq!(store.records(), []);
        assert_eq!(store.size(), VERSION.len() as u64);
    }

    /// The history of a project that nobody opened for long goes; one that is open, or young, stays.
    #[test]
    fn u18_ui159_forgotten_projects_are_swept() {
        let all = tempfile::tempdir().unwrap();
        let of = |name: &str| all.path().join(name);
        let ages = [("old", 40), ("young", 20), ("open", 40)];
        let mut open = None;
        for (name, days) in ages {
            let store = Store::open(&of(name)).unwrap();
            let then =
                std::time::SystemTime::now() - std::time::Duration::from_secs(days * 24 * 60 * 60);
            store.file.set_modified(then).unwrap();
            open = (name == "open").then_some(store).or(open);
        }
        fs::write(of("a file of another"), "x").unwrap();
        sweep(all.path(), 30);
        assert!(!of("old").exists());
        assert!(of("young").join(FILE).exists() && of("open").join(FILE).exists());
        assert!(of("a file of another").exists());
        drop(open);
    }
}
