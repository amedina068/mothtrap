//! The read of the lines of a source, with its cost.
//!
//! A visitor of a web page can send an event with thousands of frames, and one line of a source can have
//! megabytes. So each read of a line must count. The fields are private: this module is the only way
//! to the text of a line, and each way out of it counts the work first.

use sourcemap::SourceView;

/// The work for one frame: one unit for each line, for each space at its start and for each
/// `BYTES_OF_ONE_UNIT` of its text. It is about 4,000 lines of usual code. The limit is a count and not
/// a time, so a slow server gives the same hash.
pub(super) const MAX_WORK: usize = 32 * 1024;

/// The work for one event. An event can have 2,500 frames, and a visitor of a web page can send it.
/// When it is used up, the older frames have no scope, and their source line tells the function.
pub(super) const MAX_EVENT_WORK: usize = 8 * MAX_WORK;

const BYTES_OF_ONE_UNIT: usize = 64;
const BYTES_OF_A_NAME_UNIT: usize = 16;
/// A search for a word needs less time for a byte than the reader of the scopes.
const BYTES_OF_A_SEARCH_UNIT: usize = 8;

/// The text before a line, and the text of the line, where the reader searches a name.
pub(super) const MAX_SEARCH_BYTES: usize = 64 * 1024;

/// The work of one event.
#[derive(Debug, Default)]
pub(super) struct Work {
    frame: usize,
    event: usize,
}

impl Work {
    /// Starts the work of the next frame. False when the event has no work left.
    pub(super) fn next_frame(&mut self) -> bool {
        self.frame = 0;
        self.event < MAX_EVENT_WORK
    }

    fn add(&mut self, units: usize) {
        self.frame += units;
        self.event += units;
    }

    /// True when the frame has no work left.
    fn is_used_up(&self) -> bool {
        self.frame > MAX_WORK
    }

    /// Counts the search for a name in a line, which reads the line some times more.
    pub(super) fn search_name(&mut self, text: &str) {
        self.add(text.len() / BYTES_OF_A_NAME_UNIT);
    }

    /// The units of the event.
    #[cfg(test)]
    pub(super) fn units(&self) -> usize {
        self.event
    }
}

/// The lines above a line, from the nearest one up.
#[derive(Clone)]
pub(super) struct Above<'a>(std::str::Lines<'a>);

impl<'a> Above<'a> {
    /// The next line up. `None` at the start of the source, and when the frame has no work left.
    pub(super) fn next(&mut self, work: &mut Work) -> Option<&'a str> {
        if work.is_used_up() {
            return None;
        }
        let line = self.0.next_back()?;
        read(line, work)
    }
}

/// The text of a line, and the lines above it. `None` when the source does not have the line, and when
/// the line is too long.
pub(super) fn at<'a>(view: &'a SourceView, line: u32, work: &mut Work) -> Option<(&'a str, Above<'a>)> {
    let (before, own) = split(view, line)?;
    Some((read(own, work)?, Above(before.lines())))
}

/// The text of a line and the text before it, each with at most `MAX_SEARCH_BYTES`, for the search of a
/// word.
pub(super) fn near<'a>(view: &'a SourceView, line: u32, work: &mut Work) -> Option<[&'a str; 2]> {
    let (before, own) = split(view, line)?;
    let start = before.floor_char_boundary(before.len().saturating_sub(MAX_SEARCH_BYTES));
    let before = before.get(start..)?;
    let own = own.get(..own.floor_char_boundary(MAX_SEARCH_BYTES))?;
    work.add((own.len() + before.len()) / BYTES_OF_A_SEARCH_UNIT + 1);
    Some([own, before])
}

/// The bytes of space at the start of a line.
pub(super) fn indent(line: &str) -> usize {
    line.bytes()
        .take(MAX_WORK)
        .take_while(|byte| matches!(byte, b' ' | b'\t'))
        .count()
}

/// Counts the line. Returns `None` when the line used up the work, so nobody reads a very long line.
fn read<'a>(line: &'a str, work: &mut Work) -> Option<&'a str> {
    work.add(indent(line) + 1 + line.len() / BYTES_OF_ONE_UNIT);
    (!work.is_used_up()).then_some(line)
}

/// The text before the line, and the line.
fn split(view: &SourceView, line: u32) -> Option<(&str, &str)> {
    let own = view.get_line(line)?;
    // The line is a part of the source, so the difference of the addresses is its place.
    let start = own.as_ptr().addr() - view.source().as_ptr().addr();
    Some((view.source().get(..start)?, own))
}
