//! P09/AC-2: this program runs again in the sandbox, as a worker that a broken file has taken over, and tries to
//! reach what is outside. The profile is that of the tests, and they remove it.

use std::fs;
use std::io::{BufRead, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::windows::io::AsHandle;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use leview_core::edit::{Affine, Kind, Stroke, Text};
use leview_core::glyphs::Lettering;
use leview_core::ipc::{HandleValue, OpenRequest};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
};

use super::*;
use crate::drawing::{Form, Mark, Painter, Target};
use crate::fonts::Fonts;
use crate::instance::{self, Instance};
use crate::letters::{OwnFonts, Packer};
use crate::process::{Confinement, Worker};
use crate::shm::{Lent, Section};

/// Direct2D draws in the sandbox, without the graphics card and without making instructions, the same bytes as outside
/// (decision 0006). It is slower there.
#[test]
fn a_picture_is_drawn_in_the_sandbox_as_outside() {
    const MARK: &str = "leview drawing";
    let name = "sandbox::tests::a_picture_is_drawn_in_the_sandbox_as_outside";
    let drawn = || {
        let marks = crate::drawing::testing::marks();
        let sum = |bytes: &[u8]| {
            let add = |sum: u64, byte: &u8| sum.wrapping_mul(31).wrapping_add((*byte).into());
            bytes.iter().fold(7, add)
        };
        format!(
            "marks {:?}",
            marks.iter().map(|bytes| sum(bytes)).collect::<Vec<_>>()
        )
    };
    if std::env::args().any(|text| text == MARK) {
        println!("{}", drawn());
        return;
    }
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let copy = Copy::new("drawing");
    let text = inside(&copy, &["--exact", name, "--nocapture", "--", MARK]);
    assert!(text.contains(&drawn()), "{text}");
}

/// Some of the fonts that the user can choose, with letters that they may not have, and a stroke.
#[test]
fn letters_are_drawn_in_the_sandbox_as_outside() {
    write_with("letters_are_drawn_in_the_sandbox_as_outside", 30);
}

/// The same with every font and in its four styles.
#[test]
#[ignore = "it takes four minutes"]
fn every_font_is_drawn_in_the_sandbox_as_outside() {
    write_with("every_font_is_drawn_in_the_sandbox_as_outside", 1);
}

/// One of each so many fonts gives in the sandbox the same bytes as outside. Windows has no fonts there, so the worker is lent
/// the files of those that it needs (decision 0006). `name` is that of the test, which runs again inside.
fn write_with(name: &str, step: usize) {
    const MARK: &str = "leview letters";
    if std::env::args().any(|text| text == MARK) {
        return write_inside();
    }
    let fonts = Fonts::new().unwrap();
    let mut painter = Painter::new().unwrap();
    let mut packer = Packer::default();
    let mut expected = Vec::new();
    for (place, family) in fonts.families().into_iter().enumerate().step_by(step) {
        let styles = if step == 1 { 0..4 } else { 1..2 };
        for style in styles {
            let text = Text {
                content: "Ñandú, ¿qué tal? 🙂\n漢字かな עברית العربية हिन्दी 👩‍👩‍👧".to_owned(),
                font: family.name.clone(),
                size: 48,
                is_bold: style & 1 > 0,
                is_italic: style & 2 > 0,
                colour: 0xFFFFFF,
                width: None,
                extent: [0.0; 2],
            };
            let letters = fonts.letters(&text).unwrap();
            let number = (place * 4 + style) as u32;
            packer.add(number, &letters).unwrap();
            let sum = sum_of(&mut painter, Form::Letters(&letters));
            expected.push((format!("text {number} {sum}"), family.name.clone()));
        }
    }
    let stroke = stroke(&painter);
    let sum = sum_of(&mut painter, stroke);
    expected.push((format!("stroke {sum}"), "a stroke".to_owned()));
    let (lettering, files) = packer.finish();

    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let copy = Copy::new("letters");
    let confinement = Confinement {
        sandbox: Some(Sandbox::new(false)),
        ..Confinement::of_memory(4 << 30)
    };
    let (input, mut order) = std::io::pipe().unwrap();
    let (mut answer, output) = std::io::pipe().unwrap();
    let name = format!("sandbox::tests::{name}");
    let arguments = [
        "--exact",
        &name,
        "--nocapture",
        "--include-ignored",
        "--",
        MARK,
    ];
    let pipes = [input.as_handle(), output.as_handle()];
    let worker = Worker::launch(&copy.program, &arguments, pipes, &confinement).unwrap();
    drop((input, output));
    assert!(is_confined(worker.id()).unwrap());
    let lettering = serde_json::to_vec(&lettering).unwrap();
    let section = Section::of(&lettering).unwrap();
    let files: Vec<_> = files
        .iter()
        .map(|file| (worker.lend_section(file.section()).unwrap(), file.length()))
        .collect();
    let lent = (
        files,
        (worker.lend_section(&section).unwrap(), lettering.len()),
    );
    writeln!(order, "{}", serde_json::to_string(&lent).unwrap()).unwrap();
    let mut text = String::new();
    answer.read_to_string(&mut text).unwrap();
    assert!(text.contains("own fonts 0"), "{text}");
    let lines: Vec<_> = text.lines().collect();
    let wrong: Vec<_> = expected
        .iter()
        .filter(|(line, _)| !lines.contains(&line.as_str()))
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// What [`write_with`] does in the sandbox.
fn write_inside() {
    let own = Fonts::new().map_or(0, |fonts| fonts.families().len());
    println!("own fonts {own}");
    type Lending = (HandleValue, usize);
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).unwrap();
    let (files, lettering): (Vec<Lending>, Lending) = serde_json::from_str(&line).unwrap();
    let receive = |(section, length): Lending| Lent::receive(section, length).unwrap();
    let files: Vec<_> = files.into_iter().map(receive).collect();
    let lettering = receive(lettering);
    let Lettering { faces, texts } = serde_json::from_slice(lettering.bytes()).unwrap();
    let fonts = OwnFonts::lent(&files, &faces).unwrap();
    let mut painter = Painter::new().unwrap();
    for (number, runs) in texts {
        let letters = fonts.letters(runs).unwrap();
        let sum = sum_of(&mut painter, Form::Letters(&letters));
        println!("text {number} {sum}");
    }
    let stroke = stroke(&painter);
    println!("stroke {}", sum_of(&mut painter, stroke));
}

fn stroke(painter: &Painter) -> Form<'static> {
    let points: Vec<_> = (0..400_u16)
        .map(|at| {
            [
                f32::from(at) * 2.0,
                (f32::from(at) / 9.0).sin() * 90.0 + 100.0,
            ]
        })
        .collect();
    let (paths, pen) = Kind::Stroke(Stroke {
        points: points.into(),
        colour: 0,
        opacity: 100,
        thickness: 9,
    })
    .paths();
    Form::Lines(painter.lines(&paths, pen).unwrap())
}

/// A number for what is drawn, a little turned. It is not an empty picture.
fn sum_of(painter: &mut Painter, form: Form) -> u64 {
    const SIZE: [u32; 2] = [900, 220];
    let row = SIZE[0] as usize * 4;
    let mut out = vec![0; row * SIZE[1] as usize];
    let (sin, cos) = 0.05_f64.sin_cos();
    let mark = Mark {
        place: Affine {
            turn: [[cos, -sin], [sin, cos]],
            shift: [10.3, 5.1],
        },
        colour: 0xE5383B,
        opacity: 0.8,
        form,
    };
    let target = Target {
        size: SIZE,
        part: [0, 0, SIZE[0], SIZE[1]],
        out: &mut out,
        row,
    };
    painter.draw_mark(&mark, [0.0; 2], target).unwrap();
    assert!(out.iter().any(|byte| *byte > 0));
    let add = |sum: u64, byte: &u8| sum.wrapping_mul(31).wrapping_add((*byte).into());
    out.iter().fold(7, add)
}

/// There is one profile for all the tests.
static ONE: Mutex<()> = Mutex::new(());

/// A folder with a copy of this program, because its permissions change.
struct Copy {
    folder: PathBuf,
    program: PathBuf,
}

impl Copy {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("leview-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("copy.exe");
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        Self { folder, program }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = Sandbox::new(false).remove();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// What the program inside says of each thing that it tries.
fn inside(copy: &Copy, arguments: &[&str]) -> String {
    let confinement = Confinement {
        sandbox: Some(Sandbox::new(false)),
        ..Confinement::of_memory(1 << 30)
    };
    let (worker, mut answer) = Worker::tool(&copy.program, arguments, &confinement).unwrap();
    assert!(is_confined(worker.id()).unwrap());
    let mut text = String::new();
    answer.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn a_process_in_the_sandbox_reaches_nothing() {
    const MARK: &str = "leview sandbox";
    let name = "sandbox::tests::a_process_in_the_sandbox_reaches_nothing";
    let given: Vec<_> = std::env::args().collect();
    if let Some(mark) = given.iter().position(|text| text == MARK) {
        let [secret, shared, new, port, pipe] = &given[mark + 1..] else {
            panic!("other arguments");
        };
        let port: SocketAddr = port.parse().unwrap();
        println!("read {:?}", fs::read(secret).map_err(|error| error.kind()));
        println!(
            "list {:?}",
            fs::read_dir(Path::new(secret).parent().unwrap())
                .map(drop)
                .map_err(|error| error.kind())
        );
        println!(
            "write {:?}",
            fs::write(new, "x").map_err(|error| error.kind())
        );
        println!(
            "shared {:?}",
            fs::read(shared).map_err(|error| error.kind())
        );
        let instance = fs::OpenOptions::new().read(true).write(true).open(pipe);
        println!(
            "pipe {:?}",
            instance.map(drop).map_err(|error| error.kind())
        );
        println!("code {}", can_make_code());
        // Inside there is no network at all, and then the library of Rust panics.
        let connect = move || TcpStream::connect_timeout(&port, Duration::from_secs(2));
        let connected = std::thread::spawn(connect).join();
        println!("connect {}", connected.is_ok_and(|result| result.is_ok()));
        let child = std::process::Command::new("cmd").arg("/c").spawn();
        println!("start {}", child.is_ok());
        println!("end");
        return;
    }

    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let copy = Copy::new("sandbox");
    let secret = copy.folder.join("secret.txt");
    let new = copy.folder.join("new.txt");
    fs::write(&secret, "secret").unwrap();
    // One that every packaged application can read.
    let shared = copy.folder.join("shared.txt");
    fs::write(&shared, "shared").unwrap();
    let mut permission = std::process::Command::new("icacls");
    permission.arg(&shared).args(["/grant", "*S-1-15-2-1:R"]);
    assert!(permission.output().unwrap().status.success());
    // The pipe where the first Leview receives files, as `claim` makes it.
    let instance_name = format!("Leview-sandbox-{}", std::process::id());
    let request = OpenRequest { open: Vec::new() };
    let Instance::First(_first) = instance::claim(&instance_name, &request).unwrap() else {
        panic!("there is another");
    };
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    port.set_nonblocking(true).unwrap();
    let address = port.local_addr().unwrap().to_string();
    let arguments = [
        "--exact",
        name,
        "--nocapture",
        "--",
        MARK,
        secret.to_str().unwrap(),
        shared.to_str().unwrap(),
        new.to_str().unwrap(),
        &address,
        &format!(r"\\.\pipe\{instance_name}"),
    ];
    let text = inside(&copy, &arguments);
    for line in [
        "read Err(PermissionDenied)",
        "list Err(PermissionDenied)",
        "write Err(PermissionDenied)",
        "shared Err(PermissionDenied)",
        "pipe Err(PermissionDenied)",
        "code false",
        "connect false",
        "start false",
        "end",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert!(!new.exists());
    assert_eq!(port.accept().unwrap_err().kind(), ErrorKind::WouldBlock);

    // The same program outside of the sandbox reaches all of it, so what stops it is the sandbox.
    let (_worker, mut answer) =
        Worker::tool(&copy.program, &arguments, &Confinement::of_memory(1 << 30)).unwrap();
    let mut text = String::new();
    answer.read_to_string(&mut text).unwrap();
    for line in [
        "read Ok(",
        "shared Ok(",
        "pipe Ok(",
        "code true",
        "connect true",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

/// Whether this process can write instructions and run them, which is what a broken file would want.
fn can_make_code() -> bool {
    // SAFETY: new memory, which nobody uses and which ends with the process.
    let memory =
        unsafe { VirtualAlloc(None, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
    !memory.is_null()
}

#[test]
fn a_profile_that_is_removed_is_no_longer_in_windows() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let copy = Copy::new("profile");
    let sandbox = Sandbox::new(false);
    sandbox.prepare(&copy.program).unwrap();
    // Again, as after an update.
    sandbox.prepare(&copy.program).unwrap();
    assert!(sandbox.exists().unwrap());
    sandbox.remove().unwrap();
    assert!(!sandbox.exists().unwrap());
    sandbox.remove().unwrap();
}

#[test]
fn several_can_start_at_once_the_first_time() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    for _ in 0..5 {
        let copy = Copy::new("several");
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| inside(&copy, &["--exact", "nothing"]));
            }
        });
    }
}
