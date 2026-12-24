//! เฝ้าโฟลเดอร์จริงและอ่านไฟล์ด้วย FFmpeg จริง
#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use uuid::Uuid;
use ve_library::{BinView, Library};
use ve_media::FfmpegTools;
use ve_storage::database::Database;

fn temp(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("สื่อ/ย่อย")).unwrap();
    dir
}

fn tools() -> FfmpegTools {
    FfmpegTools::locate(None).expect("run scripts/fetch-ffmpeg.ps1 first")
}

fn sound(path: &Path, seconds: u32) {
    let input = format!("sine=d={seconds}");
    let args = ["-v", "error", "-y", "-f", "lavfi", "-i", &input];
    let status = Command::new(tools().ffmpeg).args(args).arg(path).status();
    assert!(status.unwrap().success());
}

fn start(dir: &Path) -> Library {
    let database = Database::open(&dir.join("app.db")).unwrap();
    Library::start(database, Some(tools()))
}

fn wait(library: &Library, what: &str, ready: impl Fn(&BinView) -> bool) -> Duration {
    let started = Instant::now();
    while !library.bins().first().is_some_and(&ready) {
        let bins = library.bins();
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{what}: {bins:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    started.elapsed()
}

fn names(library: &Library, bin: Uuid) -> Vec<String> {
    let files = library.files(bin).into_iter();
    let name = |p: PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
    files.map(|m| name(m.path)).collect()
}

#[test]
fn a_folder_is_followed_and_remembered() {
    let dir = temp("follow");
    let folder = dir.join("สื่อ");
    sound(&folder.join("a.wav"), 1);
    sound(&folder.join("ย่อย/b.wav"), 1);
    std::fs::write(folder.join("notes.txt"), "x").unwrap();
    std::fs::write(folder.join("เสีย.mp4"), "not a video").unwrap();

    let library = start(&dir);
    let (sender, events) = channel();
    library.attach(Box::new(move |change| drop(sender.send(change))));
    let bin = library.add(&folder);
    assert_eq!(library.add(&folder), bin, "the same folder is added once");
    wait(&library, "first scan", |b| b.count == 2 && b.pending == 0);
    assert_eq!(names(&library, bin), ["a.wav", "b.wav"]);
    let first = library.files(bin);

    // ไฟล์ใหม่ รวมถึงในโฟลเดอร์ย่อยที่เพิ่งสร้าง
    std::fs::create_dir(folder.join("ใหม่")).unwrap();
    sound(&folder.join("ใหม่/c.wav"), 1);
    let took = wait(&library, "new file", |b| b.count == 3);
    assert!(took < Duration::from_secs(5), "took {took:?}");
    std::thread::sleep(Duration::from_millis(200));
    let added: u32 = events.try_iter().map(|c| c.added).sum();
    assert_eq!(added, 1, "files found by the first scan are not new");

    // แก้ไข ลบ และเปลี่ยนชื่อ
    sound(&folder.join("a.wav"), 3);
    std::fs::remove_file(folder.join("ย่อย/b.wav")).unwrap();
    std::fs::rename(folder.join("ใหม่/c.wav"), folder.join("ใหม่/d.wav")).unwrap();
    let started = Instant::now();
    loop {
        let files = library.files(bin);
        let seconds = files[0].info.duration.unwrap().as_seconds();
        if names(&library, bin) == ["a.wav", "d.wav"] && seconds > 2.9 {
            assert_eq!(files[0].id, first[0].id, "selection survives");
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(10), "{files:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
    wait(&library, "broken file is reported", |b| b.unreadable == 1);
    let before = library.files(bin);
    drop(library);

    // เปิดครั้งต่อไปเห็นทันทีโดยไม่ต้องอ่านไฟล์ใหม่ แม้ไม่มี FFmpeg
    let database = Database::open(&dir.join("app.db")).unwrap();
    let library = Library::start(database, None);
    assert_eq!(library.files(bin), before);
    drop(library);

    let library = start(&dir);
    library.remove(bin);
    assert!(library.bins().is_empty());
    std::thread::sleep(Duration::from_millis(500));
    drop(library);
    assert!(start(&dir).bins().is_empty(), "removal is remembered");
    assert!(folder.join("a.wav").is_file(), "originals are untouched");
}

#[test]
fn an_unplugged_folder_comes_back() {
    let dir = temp("unplugged");
    let folder = dir.join("สื่อ");
    sound(&folder.join("a.wav"), 1);
    let library = start(&dir);
    let bin = library.add(&folder);
    wait(&library, "first scan", |b| b.count == 1);
    std::fs::rename(&folder, dir.join("ถอด")).unwrap();
    wait(&library, "gone", |b| b.missing);
    assert!(library.files(bin).is_empty());
    std::fs::rename(dir.join("ถอด"), &folder).unwrap();
    wait(&library, "back", |b| !b.missing && b.count == 1);
    sound(&folder.join("b.wav"), 1);
    wait(&library, "still watched", |b| b.count == 2);
}

#[test]
fn a_file_that_arrives_slowly_is_read_when_complete() {
    let dir = temp("slow");
    let folder = dir.join("สื่อ");
    let library = start(&dir);
    library.add(&folder);
    std::thread::sleep(Duration::from_millis(500));
    sound(&dir.join("x.m4a"), 5);
    let bytes = std::fs::read(dir.join("x.m4a")).unwrap();
    // ไฟล์ตระกูล MP4 ที่ยังไม่ครบอ่านไม่ได้ เพราะข้อมูลดัชนีอยู่ท้ายไฟล์
    let mut file = std::fs::File::create(folder.join("x.m4a")).unwrap();
    for part in bytes.chunks(bytes.len() / 4 + 1) {
        file.write_all(part).unwrap();
        file.sync_all().unwrap();
        std::thread::sleep(Duration::from_millis(800));
    }
    drop(file);
    let took = wait(&library, "complete", |b| b.count == 1);
    assert!(took < Duration::from_secs(5), "took {took:?}");
    assert_eq!(library.bins()[0].unreadable, 0);
}
