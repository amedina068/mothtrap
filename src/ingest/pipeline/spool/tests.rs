use std::assert_matches;
use std::io::Write;
use std::sync::Weak;

use super::frame::{HEADER_BYTES, frame, parse_frames};
use super::reader::{CURSOR_FILE, CURSOR_TMP_FILE, write_cursor};
use super::*;

fn records(reader: &mut Reader) -> Vec<Vec<u8>> {
    let read = reader.read(1000).unwrap();
    if let Some(last) = read.last() {
        reader.ack(last.end, read.len() as u64).unwrap();
    }
    read.into_iter().map(|r| r.bytes).collect()
}

#[tokio::test]
async fn records_come_back_in_order_and_files_go_away() {
    let dir = tempfile::tempdir().unwrap();
    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();

    spool.append(1, vec![b"one".to_vec(), b"two".to_vec()]).await.unwrap();
    assert_eq!(spool.pending(), 2);
    assert_eq!(records(&mut reader), vec![b"one".to_vec(), b"two".to_vec()]);
    assert_eq!(spool.pending(), 0);
    assert_eq!(records(&mut reader), [] as [Vec<u8>; 0]);
}

#[tokio::test]
async fn a_restart_reads_the_records_that_were_not_acknowledged() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
        spool
            .append(1, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()])
            .await
            .unwrap();
        // The worker reads and acknowledges one record, then the
        // process stops.
        let first = reader.read(1).unwrap();
        reader.ack(first[0].end, 1).unwrap();
    }

    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    assert_eq!(spool.pending(), 2);
    assert_eq!(records(&mut reader), vec![b"b".to_vec(), b"c".to_vec()]);

    // New records go to a new segment. The old segment is deleted.
    spool.append(1, vec![b"d".to_vec()]).await.unwrap();
    assert_eq!(records(&mut reader), vec![b"d".to_vec()]);
    assert_eq!(segment_ids(dir.path()).unwrap().len(), 1);
}

#[tokio::test]
async fn a_partial_record_at_the_end_of_a_file_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (spool, _reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
        spool.append(1, vec![b"whole".to_vec()]).await.unwrap();
    }
    // A crash during a write leaves half of a record.
    let path = segment_path(dir.path(), 1);
    let mut file = OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(&[200, 0, 0, 0, 1, 2]).unwrap();
    drop(file);

    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    assert_eq!(records(&mut reader), vec![b"whole".to_vec()]);
    spool.append(1, vec![b"next".to_vec()]).await.unwrap();
    assert_eq!(records(&mut reader), vec![b"next".to_vec()]);
    assert!(!path.exists(), "the old segment is deleted");
}

#[tokio::test]
async fn rewind_returns_the_same_records() {
    let dir = tempfile::tempdir().unwrap();
    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    spool.append(1, vec![b"x".to_vec(), b"y".to_vec()]).await.unwrap();
    assert_eq!(reader.read(10).unwrap().len(), 2);
    reader.rewind();
    assert_eq!(records(&mut reader), vec![b"x".to_vec(), b"y".to_vec()]);
}

#[tokio::test]
async fn rewind_to_starts_after_the_acknowledged_records() {
    let dir = tempfile::tempdir().unwrap();
    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    spool
        .append(1, vec![b"x".to_vec(), b"y".to_vec(), b"z".to_vec()])
        .await
        .unwrap();
    let read = reader.read(10).unwrap();
    assert_eq!(read.len(), 3);
    // The worker wrote "x" and could not write "y".
    reader.ack(read[0].end, 1).unwrap();
    reader.rewind_to(read[0].end);
    assert_eq!(spool.pending(), 2);
    assert_eq!(records(&mut reader), vec![b"y".to_vec(), b"z".to_vec()]);
    assert_eq!(spool.pending(), 0);
}

fn project_record(project: i64) -> Vec<u8> {
    format!("{{\"project_id\":{project}}}\n{}", "x".repeat(100)).into_bytes()
}

#[tokio::test]
async fn each_project_has_a_share_of_the_spool() {
    let dir = tempfile::tempdir().unwrap();
    let frame = (project_record(7).len() + HEADER_BYTES) as u64;
    {
        let (spool, mut reader) = Spool::open(dir.path(), 1000, 3 * frame).unwrap();
        spool.append(7, vec![project_record(7); 3]).await.unwrap();
        assert_eq!(spool.project_bytes(7), 3 * frame);
        assert_matches!(
            spool.append(7, vec![project_record(7)]).await,
            Err(SpoolError::ProjectFull)
        );
        // Another project has its own share.
        spool.append(8, vec![project_record(8)]).await.unwrap();

        // The ack of the worker gives the share back.
        let read = reader.read(1).unwrap();
        reader.ack(read[0].end, 1).unwrap();
        assert_eq!(spool.project_bytes(7), 2 * frame);
    }

    // A restart counts the records that the worker did not acknowledge.
    let (spool, mut reader) = Spool::open(dir.path(), 1000, 3 * frame).unwrap();
    assert_eq!(spool.project_bytes(7), 2 * frame);
    assert_eq!(spool.project_bytes(8), frame);
    let read = reader.read(10).unwrap();
    reader.rewind();
    let again = reader.read(10).unwrap();
    assert_eq!(read.len(), again.len());
    reader.ack(again[2].end, 3).unwrap();
    assert_eq!(spool.project_bytes(7), 0);
    assert_eq!(spool.project_bytes(8), 0);
}

#[test]
fn the_size_alarm_fires_one_time_for_each_crossing() {
    let mut alarm = SizeAlarm::default();
    let changes: Vec<Option<bool>> = [79, 80, 81, 80, 81, 75, 70, 69, 81, 82]
        .iter()
        .map(|percent| alarm.update(*percent))
        .collect();
    let (high, normal) = (Some(true), Some(false));
    assert_eq!(changes, [None, high, None, None, None, None, None, normal, high, None]);
}

#[tokio::test]
async fn the_spool_marks_81_percent_as_high() {
    let dir = tempfile::tempdir().unwrap();
    let (spool, _reader) = Spool::open(dir.path(), 1000, 1 << 30).unwrap();
    // 792 bytes with the record header: 79 percent.
    spool.append(1, vec![vec![0; 784]]).await.unwrap();
    assert!(!spool.is_high());
    // 810 bytes: 81 percent.
    spool.append(1, vec![vec![0; 10]]).await.unwrap();
    assert!(spool.is_high());
}

#[tokio::test]
async fn a_second_open_of_the_same_folder_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (spool, reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    let Err(error) = Spool::open(dir.path(), 1 << 30, 1 << 30) else {
        panic!("two spools opened the same folder");
    };
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock, "{error}");
    drop((spool, reader));
    assert!(Spool::open(dir.path(), 1 << 30, 1 << 30).is_ok());
}

/// Writes one record in a segment of its own, as each start opens a new segment.
async fn segment_with(dir: &Path, bytes: &[u8]) -> Position {
    let (spool, mut reader) = Spool::open(dir, 1 << 30, 1 << 30).unwrap();
    spool.append(1, vec![bytes.to_vec()]).await.unwrap();
    let read = reader.read(1000).unwrap();
    reader.rewind();
    read.last().unwrap().end
}

#[tokio::test]
async fn the_open_deletes_the_segments_before_the_cursor() {
    let dir = tempfile::tempdir().unwrap();
    segment_with(dir.path(), b"one").await;
    let second = segment_with(dir.path(), b"two").await;
    assert_eq!(second.segment, 2);
    // A stop after the cursor write and before the delete of segment 1.
    write_cursor(dir.path(), second).unwrap();

    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    assert!(!segment_path(dir.path(), 1).exists(), "the acknowledged segment stays");
    assert_eq!(spool.size(), fs::metadata(segment_path(dir.path(), 2)).unwrap().len());
    assert_eq!(spool.pending(), 0);
    assert_eq!(records(&mut reader), [] as [Vec<u8>; 0]);
}

#[tokio::test]
async fn a_cursor_after_the_last_segment_deletes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    segment_with(dir.path(), b"one").await;
    fs::write(dir.path().join(CURSOR_FILE), "9 100").unwrap();

    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    assert_eq!(spool.pending(), 1);
    assert_eq!(records(&mut reader), vec![b"one".to_vec()]);
}

#[tokio::test]
async fn a_cursor_inside_a_record_reads_the_segment_from_its_start() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (spool, _reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
        spool
            .append(1, vec![b"first".to_vec(), b"second".to_vec()])
            .await
            .unwrap();
    }
    // The cursor format of v0.3.6, cut by a stop during the write: "1 13" became "1 1".
    fs::write(dir.path().join(CURSOR_FILE), "1 1").unwrap();

    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    assert_eq!(spool.pending(), 2);
    assert_eq!(records(&mut reader), vec![b"first".to_vec(), b"second".to_vec()]);
}

#[tokio::test]
async fn the_cursor_of_v0_3_6_still_reads() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (spool, _reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
        spool
            .append(1, vec![b"first".to_vec(), b"second".to_vec()])
            .await
            .unwrap();
    }
    // "first" is 5 bytes and its header 8 bytes.
    fs::write(dir.path().join(CURSOR_FILE), "1 13").unwrap();

    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    assert_eq!(spool.pending(), 1);
    assert_eq!(records(&mut reader), vec![b"second".to_vec()]);
    assert_eq!(fs::read_to_string(dir.path().join(CURSOR_FILE)).unwrap(), "1 27");
    assert!(!dir.path().join(CURSOR_TMP_FILE).exists());
}

/// Takes the write permission of a folder. Returns false when the process can still write,
/// for example as root. The test then has nothing to show.
fn read_only(dir: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o500)).unwrap();
    let probe = dir.join("probe");
    if File::create(&probe).is_ok() {
        fs::remove_file(probe).unwrap();
        writable(dir);
        return false;
    }
    true
}

fn writable(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
}

#[tokio::test]
async fn a_segment_that_cannot_be_deleted_is_deleted_by_the_next_ack() {
    let dir = tempfile::tempdir().unwrap();
    segment_with(dir.path(), b"one").await;
    segment_with(dir.path(), b"two").await;
    let (_spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    let read = reader.read(1000).unwrap();
    assert_eq!(read.len(), 2);

    if !read_only(dir.path()) {
        return;
    }
    let failed = reader.ack(read[1].end, 2);
    writable(dir.path());
    assert!(failed.is_err());
    assert_eq!(segment_ids(dir.path()).unwrap(), vec![1, 2, 3]);

    reader.ack(read[1].end, 0).unwrap();
    assert_eq!(segment_ids(dir.path()).unwrap(), vec![3]);
}

fn request(bytes: &[u8]) -> (Request, oneshot::Receiver<io::Result<()>>) {
    let (done, wait) = oneshot::channel();
    (
        Request {
            records: vec![bytes.to_vec()],
            project: 7,
            bytes: frame_size(bytes),
            done,
        },
        wait,
    )
}

#[tokio::test]
async fn a_failed_write_gives_the_share_back_with_no_handler() {
    let dir = tempfile::tempdir().unwrap();
    let (spool, _reader) = Spool::open(dir.path().join("spool"), 1 << 30, 1 << 30).unwrap();
    let (mut writer, _committed) = writer_on_a_read_only_file(dir.path());
    writer.inner = Arc::downgrade(&spool.inner);
    let (record, wait) = request(b"one");
    spool.projects().insert(7, record.bytes);
    // The handler stopped waiting.
    drop(wait);

    writer.write_group(vec![record], &mut Vec::new());
    assert_eq!(spool.project_bytes(7), 0);
}

#[tokio::test]
async fn the_records_of_one_request_are_in_one_group() {
    let dir = tempfile::tempdir().unwrap();
    let (mut writer, committed) = writer_on_a_read_only_file(dir.path());
    let (first, wait) = request(b"one");
    writer.write_group(vec![first], &mut Vec::new());
    assert!(wait.await.unwrap().is_err());

    let (mut both, wait) = request(b"two");
    both.records.push(b"three".to_vec());
    writer.write_group(vec![both], &mut Vec::new());
    wait.await.unwrap().unwrap();
    assert_eq!(
        *committed.borrow(),
        Position {
            segment: 2,
            offset: 11 + 13
        }
    );
}

/// A writer on a file that refuses each write and each `set_len`.
fn writer_on_a_read_only_file(dir: &Path) -> (Writer, watch::Receiver<Position>) {
    File::create(segment_path(dir, 1)).unwrap();
    let file = File::open(segment_path(dir, 1)).unwrap();
    let (committed, receiver) = watch::channel(Position { segment: 1, offset: 0 });
    let writer = Writer {
        dir: dir.to_path_buf(),
        file,
        segment: 1,
        offset: 0,
        committed,
        inner: Weak::new(),
        broken: false,
    };
    (writer, receiver)
}

#[test]
fn a_failed_write_that_cannot_be_cut_starts_a_new_segment() {
    let dir = tempfile::tempdir().unwrap();
    let (mut writer, committed) = writer_on_a_read_only_file(dir.path());
    let mut buffer = Vec::new();

    let (first, wait) = request(b"one");
    writer.write_group(vec![first], &mut buffer);
    assert!(wait.blocking_recv().unwrap().is_err());
    assert_eq!(writer.segment, 2);

    let (second, wait) = request(b"two");
    writer.write_group(vec![second], &mut buffer);
    wait.blocking_recv().unwrap().unwrap();
    assert_eq!(*committed.borrow(), Position { segment: 2, offset: 11 });
}

#[test]
fn a_writer_with_no_new_segment_refuses_each_write_until_one_starts() {
    let dir = tempfile::tempdir().unwrap();
    let (mut writer, committed) = writer_on_a_read_only_file(dir.path());
    let mut buffer = Vec::new();
    if !read_only(dir.path()) {
        return;
    }

    let (first, wait) = request(b"one");
    writer.write_group(vec![first], &mut buffer);
    assert!(wait.blocking_recv().unwrap().is_err());
    let (second, wait) = request(b"two");
    writer.write_group(vec![second], &mut buffer);
    let refused = wait.blocking_recv().unwrap();
    writable(dir.path());
    assert!(refused.is_err());
    assert!(writer.broken);
    assert_eq!(writer.segment, 1);

    let (third, wait) = request(b"three");
    writer.write_group(vec![third], &mut buffer);
    wait.blocking_recv().unwrap().unwrap();
    assert!(!writer.broken);
    assert_eq!(*committed.borrow(), Position { segment: 2, offset: 13 });
}

#[test]
fn the_parse_stops_after_the_records_that_the_reader_takes() {
    let mut buffer = Vec::new();
    frame(&mut buffer, b"one");
    frame(&mut buffer, b"two");
    frame(&mut buffer, b"three");
    let parsed = parse_frames(&buffer, 100, 2);
    assert_eq!(parsed, vec![(111, &b"one"[..]), (122, &b"two"[..])]);
    assert_eq!(parse_frames(&buffer, 0, usize::MAX).len(), 3);
}

#[tokio::test]
async fn a_read_returns_at_most_max_records_and_the_next_read_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    spool
        .append(1, vec![b"a".to_vec(), b"b".to_vec(), b"c".to_vec()])
        .await
        .unwrap();
    let first = reader.read(2).unwrap();
    assert_eq!(first.len(), 2);
    let rest = reader.read(2).unwrap();
    assert_eq!(
        rest.iter().map(|r| r.bytes.clone()).collect::<Vec<_>>(),
        vec![b"c".to_vec()]
    );
}

#[tokio::test]
async fn a_full_spool_refuses_records() {
    let dir = tempfile::tempdir().unwrap();
    let (spool, _reader) = Spool::open(dir.path(), 10, 1 << 30).unwrap();
    spool.append(1, vec![vec![0; 20]]).await.unwrap();
    assert!(spool.is_full());
    assert_matches!(spool.append(1, vec![b"x".to_vec()]).await, Err(SpoolError::Full));
}

#[tokio::test]
async fn a_read_stops_at_the_byte_limit_of_a_batch() {
    let dir = tempfile::tempdir().unwrap();
    let (spool, mut reader) = Spool::open(dir.path(), 1 << 30, 1 << 30).unwrap();
    let mib = |size: usize, byte: u8| vec![byte; size * 1024 * 1024];
    // The third record does not fit the first batch. The fifth does not fit after the fourth.
    let records = vec![mib(3, 1), mib(3, 2), mib(3, 3), mib(7, 4), mib(2, 5)];
    spool.append(1, records.clone()).await.unwrap();

    let mut batches = Vec::new();
    loop {
        let read = reader.read(500).unwrap();
        let Some(last) = read.last() else { break };
        reader.ack(last.end, read.len() as u64).unwrap();
        batches.push(
            read.iter()
                .map(|record| (record.bytes[0], record.bytes.len()))
                .collect::<Vec<_>>(),
        );
    }

    let of = |range: std::ops::Range<usize>| {
        records[range]
            .iter()
            .map(|record| (record[0], record.len()))
            .collect::<Vec<_>>()
    };
    assert_eq!(batches, vec![of(0..2), of(2..3), of(3..4), of(4..5)]);
    assert_eq!(spool.pending(), 0);
}
