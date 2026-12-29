//! The UI side of a save: starts an export worker for each one, puts the file in its place when it is whole, and leaves
//! nothing if it fails or is cancelled (architecture, sections 5.3 and 5.8).
//!
//! It depends only on `workers`, so that `tests/saving.rs` can use it with real workers.

use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use futures_channel::{mpsc as stream, oneshot};
use leview_core::edit::{EditDoc, Kind};
use leview_core::export_plan::{Contents, ExportPlan};
use leview_core::glyphs::Lettering;
use leview_core::ipc::{
    Block, Edits, ExportCommand, ExportEvent, ExportMetadata, Exported, Reply, Request,
    write_message,
};
use leview_core::limits::EXPORT_WORKER_BYTES;
use leview_core::save::{ExportOptions, info_of, numbered};
use leview_core::{Error, ErrorKind, trace};
use leview_media::{EXPORTER, PROBE, contents, key_before};
use leview_win::file::FileId;
use leview_win::fonts::Fonts;
use leview_win::letters::{FontFile, Packer};
use leview_win::locale::Regional;
use leview_win::process::{Confinement, Pipes, Worker};
use leview_win::sandbox::Sandbox;
use leview_win::save_file::{self, NewFile, Place};
use leview_win::shm::Section;
use serde::Deserialize;

use super::workers::{Pending, Picture, listen};

/// Processor time without any news after which a worker is taken as lost. The slowest format says nothing until it has
/// finished, and the largest picture takes it about half of this.
const PATIENCE: Duration = Duration::from_secs(120);
/// How often it is looked at whether somebody still waits.
const STEP: Duration = Duration::from_millis(50);

/// What is saved, and how.
#[derive(Clone)]
pub struct Order {
    /// As it was opened.
    pub picture: Arc<Picture>,
    /// What the user has done to it.
    pub edit: EditDoc,
    pub options: ExportOptions,
    pub metadata: ExportMetadata,
}

/// A video that is saved, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Film {
    pub file: PathBuf,
    /// Which one it was when its plan was made.
    pub known: FileId,
    pub plan: ExportPlan,
}

/// Where it is saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub path: PathBuf,
    pub place: Place,
    /// The file that a copy must never touch.
    pub original: Option<FileId>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saved {
    Done {
        /// The file that was there before, with another name, if Windows did not let it be deleted.
        leftover: Option<PathBuf>,
        /// Something of the picture is hidden, and the new file may still have a small copy of the old one beside its content.
        is_exposed: bool,
    },
    /// Windows failed halfway: the file that was there and the new one are whole, with these names, and neither has its
    /// own.
    Aside {
        old: PathBuf,
        new: PathBuf,
        /// Without it, nobody could look at how they are.
        is_certain: bool,
    },
    /// Nothing was touched: this file is there, and the user has to say what to do with it.
    Taken(FileId),
    /// Nothing was touched: the copy would have been written over its original.
    IsOriginal,
    /// Nothing was touched: the video is not the one that the user has cut any more.
    Changed,
    /// Nothing was touched, because the user did not want it any more.
    Cancelled,
}

#[cfg(test)]
impl Saved {
    /// Everything is as it should be.
    pub const DONE: Self = Self::Done {
        leftover: None,
        is_exposed: false,
    };
}

/// Who follows a save. When it goes away, the save is cancelled.
pub struct Follower {
    cancelled: Arc<AtomicBool>,
}

/// How much is done, from 0 to 100.
pub type Progress = stream::UnboundedReceiver<u8>;

/// The other side of it.
pub struct Followed {
    cancelled: Arc<AtomicBool>,
    progress: stream::UnboundedSender<u8>,
}

/// The two sides of a save.
pub fn follow() -> (Follower, Progress, Followed) {
    let cancelled = Arc::<AtomicBool>::default();
    let (sender, progress) = stream::unbounded();
    let followed = Followed {
        cancelled: cancelled.clone(),
        progress: sender,
    };
    (Follower { cancelled }, progress, followed)
}

impl Follower {
    /// Asks it to stop. It has not stopped until it says how it ended.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Followed {
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn tell(&self, percent: u8) {
        // Whoever follows it may look only at how it ends.
        let _ = self.progress.unbounded_send(percent.min(100));
    }
}

/// Who saves the images and the videos. The tests of the interface use another one.
pub trait Saver: Send + Sync {
    /// How the user writes numbers.
    fn regional(&self) -> Pending<Regional>;
    /// Which file has that name, if there is one.
    fn look(&self, path: PathBuf) -> Pending<Option<FileId>>;
    /// How many bytes a file would have. If nobody waits for it any more, it stops.
    fn estimate(&self, order: Order) -> Pending<u64>;
    fn save(&self, order: Order, target: Target, followed: Followed) -> Pending<Saved>;
    /// Saves a new file in that folder, with that name or with the next number if there is one already. It says which file
    /// it is. Nothing that was there is touched.
    fn save_beside(&self, order: Order, folder: PathBuf, name: String) -> Pending<PathBuf>;
    /// What tracks a video has.
    fn contents(&self, file: PathBuf) -> Pending<Contents>;
    /// Where the last key picture of a video is at or before a point, both in millionths of a second.
    fn key_before(&self, file: PathBuf, contents: Arc<Contents>, at_us: u64) -> Pending<u64>;
    fn save_film(&self, film: Film, target: Target, followed: Followed) -> Pending<Saved>;
}

/// Saves with processes of `program` in that sandbox.
pub struct Exporter {
    program: PathBuf,
    sandbox: Sandbox,
}

impl Exporter {
    pub fn new(program: PathBuf, sandbox: Sandbox) -> Self {
        Self { program, sandbox }
    }
}

impl Saver for Exporter {
    fn regional(&self) -> Pending<Regional> {
        in_thread(|_| Ok(Regional::of_user()))
    }

    fn look(&self, path: PathBuf) -> Pending<Option<FileId>> {
        in_thread(move |_| Ok(save_file::identify(&path)?))
    }

    fn estimate(&self, order: Order) -> Pending<u64> {
        let (program, sandbox) = (self.program.clone(), self.sandbox);
        in_thread(move |is_needless| {
            let bytes = export(&program, sandbox, &order, None, is_needless, &|_| {})?;
            // Nobody receives this one.
            bytes.ok_or_else(|| Error::new(ErrorKind::Internal, "it was cancelled"))
        })
    }

    fn save(&self, order: Order, target: Target, followed: Followed) -> Pending<Saved> {
        let (program, sandbox) = (self.program.clone(), self.sandbox);
        in_thread(move |_| told(save(&program, sandbox, &order, &target, &followed)))
    }

    fn save_beside(&self, order: Order, folder: PathBuf, name: String) -> Pending<PathBuf> {
        /// More files than anybody saves with the same name.
        const MOST: u32 = 9_999;
        let (program, sandbox) = (self.program.clone(), self.sandbox);
        in_thread(move |_| {
            let extension = info_of(order.options.format).extensions.first();
            let extension = extension.copied().unwrap_or_default();
            let (_follower, _, followed) = follow();
            for number in 1..=MOST {
                let path = folder.join(format!("{}.{extension}", numbered(&name, number)));
                if save_file::identify(&path)?.is_some() {
                    continue;
                }
                let target = Target {
                    path,
                    place: Place::Free,
                    original: None,
                };
                match save(&program, sandbox, &order, &target, &followed)? {
                    Saved::Done { .. } => {
                        trace::event("frame_saved");
                        return Ok(target.path);
                    }
                    // Another program has just taken that name.
                    Saved::Taken(_) => {}
                    Saved::Aside { .. } | Saved::IsOriginal | Saved::Changed | Saved::Cancelled => {
                        break;
                    }
                }
            }
            Err(Error::new(ErrorKind::Internal, "there is no name for it"))
        })
    }

    fn contents(&self, file: PathBuf) -> Pending<Contents> {
        let probe = self.program.with_file_name(PROBE);
        in_thread(move |is_needless| contents(&probe, &file, is_needless))
    }

    fn key_before(&self, file: PathBuf, contents: Arc<Contents>, at_us: u64) -> Pending<u64> {
        let probe = self.program.with_file_name(PROBE);
        in_thread(move |is_needless| key_before(&probe, &file, &contents, at_us, is_needless))
    }

    fn save_film(&self, film: Film, target: Target, followed: Followed) -> Pending<Saved> {
        let program = self.program.with_file_name(EXPORTER);
        in_thread(move |_| told(save_film(&program, &film, &target, &followed)))
    }
}

/// Writes down how a save has ended.
fn told(saved: Result<Saved, Error>) -> Result<Saved, Error> {
    match &saved {
        Ok(Saved::Done { .. }) => trace::event("saved"),
        Ok(Saved::Aside { .. }) => trace::event("save_aside"),
        Ok(Saved::Cancelled) => trace::event("save_cancelled"),
        Ok(Saved::Taken(_) | Saved::IsOriginal | Saved::Changed) => trace::event("save_stopped"),
        Err(error) => trace::failure("save_failed", error),
    }
    saved
}

/// Runs what waits for the disk or for a process in a thread of its own. `work` is told how to know whether nobody
/// waits for it any more.
fn in_thread<T: Send + 'static>(
    work: impl FnOnce(&dyn Fn() -> bool) -> Result<T, Error> + Send + 'static,
) -> Pending<T> {
    let (sender, pending) = oneshot::channel();
    // If there is no thread, the answer never arrives, which is an error.
    let _ = thread::Builder::new()
        .name("saving".to_owned())
        .spawn(move || {
            let result = work(&|| sender.is_canceled());
            let _ = sender.send(result);
        });
    pending
}

fn save(
    program: &std::path::Path,
    sandbox: Sandbox,
    order: &Order,
    target: &Target,
    followed: &Followed,
) -> Result<Saved, Error> {
    let write = |file: &File| {
        let is_cancelled = || followed.is_cancelled();
        let tell = |percent| followed.tell(percent);
        let bytes = export(program, sandbox, order, Some(file), &is_cancelled, &tell)?;
        Ok(bytes.is_some())
    };
    let saved = put(target, followed, write)?;
    Ok(match saved {
        Saved::Done { leftover, .. } => Saved::Done {
            leftover,
            is_exposed: order.edit.hides() && keeps_copies(&target.path),
        },
        other => other,
    })
}

fn save_film(
    program: &std::path::Path,
    film: &Film,
    target: &Target,
    followed: &Followed,
) -> Result<Saved, Error> {
    let is_changed = || -> Result<bool, Error> {
        let there = save_file::identify(&film.file)?;
        let there = there.ok_or_else(|| Error::new(ErrorKind::NotFound, "the video is gone"))?;
        Ok(there != film.known)
    };
    // Its plan would be that of another video.
    if is_changed()? {
        return Ok(Saved::Changed);
    }
    let mut has_changed = false;
    let saved = put(target, followed, |file| {
        // Before it takes a minute to find out.
        if let Some(bytes) = film.plan.bytes
            && save_file::room_for(&target.path).is_ok_and(|room| room < bytes)
        {
            let detail = format!("it needs {bytes} bytes");
            return Err(Error::new(ErrorKind::DiskFull, detail));
        }
        let is_written = leview_media::export(
            program,
            &film.file,
            &film.plan,
            file,
            || followed.is_cancelled(),
            |percent| followed.tell(percent),
        )?;
        // Or in the meantime.
        has_changed = is_written && is_changed()?;
        Ok(is_written && !has_changed)
    })?;
    Ok(if has_changed { Saved::Changed } else { saved })
}

/// Puts a new file in its place once `write` has written it, which says whether it has finished.
fn put(
    target: &Target,
    followed: &Followed,
    write: impl FnOnce(&File) -> Result<bool, Error>,
) -> Result<Saved, Error> {
    // It may be the original by another path, which only Windows knows.
    let is_original = |there: Option<FileId>| {
        let original = target.original.zip(there);
        original.is_some_and(|(original, there)| original.is_same_file(&there))
    };
    if is_original(save_file::identify(&target.path)?) {
        return Ok(Saved::IsOriginal);
    }
    let new = NewFile::create(&target.path)?;
    if !write(new.file()?)? || followed.is_cancelled() {
        return Ok(Saved::Cancelled);
    }
    Ok(
        match new.finish(target.place, || followed.is_cancelled())? {
            save_file::Outcome::Done { leftover } => Saved::Done {
                leftover,
                is_exposed: false,
            },
            save_file::Outcome::Cancelled => Saved::Cancelled,
            save_file::Outcome::Aside {
                old,
                new,
                is_certain,
            } => Saved::Aside {
                old,
                new,
                is_certain,
            },
            save_file::Outcome::Taken(there) if is_original(Some(there)) => Saved::IsOriginal,
            save_file::Outcome::Taken(there) => Saved::Taken(there),
        },
    )
}

/// Takes away what may be a small copy of the old picture in the file that has taken its place. It says whether one may
/// still be there.
pub fn keeps_copies(path: &std::path::Path) -> bool {
    let forgotten = save_file::forget_streams(path);
    forgotten
        .inspect_err(|error| trace::failure("streams_stay", error))
        .is_err()
}

/// A line of the worker.
#[derive(Deserialize)]
#[serde(untagged)]
enum Message {
    Event(ExportEvent),
    Reply(Reply<Exported>),
}

/// The letters of all the texts, and the files of their fonts.
fn letter(edit: &EditDoc) -> io::Result<(Lettering, Vec<FontFile>)> {
    let mut packer = Packer::default();
    let mut fonts = None;
    for object in &edit.objects {
        if let Kind::Text(text) = &object.kind {
            let fonts = match &fonts {
                Some(fonts) => fonts,
                None => fonts.insert(Fonts::new()?),
            };
            packer.add(object.id, &fonts.lay_out(text)?.letters()?)?;
        }
    }
    Ok(packer.finish())
}

/// Gives a worker what the user has done to a picture, if there is something, and the files of the fonts of its texts. Each
/// letter already has its font and its place, which are those that the editor shows (decision 0006).
pub fn lend_edits(worker: &Worker, edit: &EditDoc) -> Result<(Option<Block>, Vec<Block>), Error> {
    if *edit == EditDoc::default() {
        return Ok((None, Vec::new()));
    }
    // What is wrong with a font is not wrong with a file of the user.
    let (lettering, files) =
        letter(edit).map_err(|error| Error::new(ErrorKind::Internal, error))?;
    let edits = Edits {
        doc: edit.clone(),
        lettering,
    };
    let edits =
        serde_json::to_vec(&edits).map_err(|error| Error::new(ErrorKind::Internal, error))?;
    // The worker has them although this process lets go of them.
    let lend = |section: &Section, length| -> io::Result<Block> {
        Ok(Block {
            section: worker.lend_section(section)?,
            length,
        })
    };
    let files = files.iter().map(|file| lend(file.section(), file.length()));
    let files = files.collect::<io::Result<Vec<_>>>()?;
    let edit = lend(&Section::of(&edits)?, edits.len())?;
    Ok((Some(edit), files))
}

/// Has a new process write a picture in a file, or only say how large it would be. Nothing if it was cancelled. When it
/// returns, the process has ended.
fn export(
    program: &std::path::Path,
    sandbox: Sandbox,
    order: &Order,
    file: Option<&File>,
    is_cancelled: &dyn Fn() -> bool,
    tell: &dyn Fn(u8),
) -> Result<Option<u64>, Error> {
    if is_cancelled() {
        return Ok(None);
    }
    let trace = trace::file();
    let confinement = Confinement {
        memory: EXPORT_WORKER_BYTES,
        sandbox: Some(sandbox),
        trace: trace.as_ref(),
        is_behind: false,
    };
    let (worker, Pipes { requests, replies }) = Worker::start(program, "export", &confinement)?;
    let mut requests = requests;
    let (edit, fonts) = lend_edits(&worker, &order.edit)?;
    let request = Request {
        id: 1,
        command: ExportCommand::Export {
            pixels: worker.lend_section(&order.picture.section)?,
            size: order.picture.size,
            edit,
            fonts,
            options: order.options,
            metadata: order.metadata.clone(),
            file: file.map(|file| worker.give_output(file)).transpose()?,
        },
    };
    write_message(&mut requests, &request)?;
    let (sender, lines) = mpsc::channel();
    listen(replies, move |line| sender.send(line).is_ok())?;

    let lost = |reason: &str| Err(Error::new(ErrorKind::Internal, reason));
    let mut heard = Duration::ZERO;
    let result = loop {
        if is_cancelled() {
            break Ok(None);
        }
        match lines.recv_timeout(STEP) {
            Ok(Some(line)) => match serde_json::from_slice(&line) {
                Ok(Message::Event(ExportEvent::Progress { percent })) => {
                    heard = worker.processor_time().unwrap_or_default();
                    tell(percent);
                }
                Ok(Message::Reply(reply)) if reply.id == request.id => {
                    break Result::from(reply.outcome).map(|exported| Some(exported.bytes));
                }
                _ => break lost("the reply makes no sense"),
            },
            Ok(None) | Err(RecvTimeoutError::Disconnected) => break lost("the worker crashed"),
            Err(RecvTimeoutError::Timeout) => {
                let now = worker.processor_time().unwrap_or_default();
                if now.saturating_sub(heard) > PATIENCE {
                    break lost("the worker does not finish");
                }
            }
        }
    };
    // It has the file open until it ends.
    worker.end();
    result
}
