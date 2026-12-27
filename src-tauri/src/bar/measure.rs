//! By hand: what the bar looks like, and what it costs.

use std::time::Duration;

use super::{card, draw, pretend, strip, window};

/// Each state as a picture, on gray, into the folder in `BAR_PICTURES`.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures() {
    let Some(dir) = std::env::var_os("BAR_PICTURES").map(std::path::PathBuf::from) else {
        return;
    };
    let pen = draw::Pen::new().unwrap();
    let save = |name: &str, frame: &strip::Frame, colors, scale: f32| {
        let (width, height) = (
            (frame.width * scale).round() as i32,
            (frame.height * scale).round() as i32,
        );
        let canvas = pen.canvas(width + 8, height + 8).unwrap();
        pen.draw(&canvas, frame, colors, (4.0, scale), None).unwrap();
        let on_gray = canvas.pixels().as_chunks::<4>().0.iter().flat_map(|p| {
            let under = 0x8c * (255 - u32::from(p[3])) / 255;
            [p[2], p[1], p[0]].map(|c| (u32::from(c) + under).min(255) as u8)
        });
        let file = std::fs::File::create(dir.join(format!("{name}-{}.png", (scale * 100.0) as u32))).unwrap();
        let mut png = png::Encoder::new(file, canvas.size.cx as u32, canvas.size.cy as u32);
        png.set_color(png::ColorType::Rgb);
        let rgb: Vec<u8> = on_gray.collect();
        png.write_header().unwrap().write_image_data(&rgb).unwrap();
    };
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for name in pretend::EACH {
            let frame = pretend::strip(name)
                .unwrap()
                .laid_out(None, scale, |t, f| pen.wide(t, f));
            save(name, &frame, &strip::look::DARK, scale);
            save(&format!("{name}-light"), &frame, &strip::look::LIGHT, scale);
            let strip = pretend::strip(name).unwrap();
            let Some(more) = pretend::more(&strip) else { continue };
            let card = card::under(frame, &strip, &more, (scale, false), |t, f, room| pen.big(t, f, room));
            save(&format!("card-{name}"), &card, &strip::look::DARK, scale);
            save(&format!("card-{name}-light"), &card, &strip::look::LIGHT, scale);
        }
    }
    let of = |name, word| {
        let strip = pretend::strip(name).unwrap();
        strip.laid_out(word, 2.0, |t, f| pen.wide(t, f))
    };
    let (well, word) = (of("well", None), of("charging", Some("Charging")));
    let strip = pretend::strip("waiting").unwrap();
    let more = pretend::more(&strip).unwrap();
    let bar = of("waiting", None);
    let card = card::under(bar.clone(), &strip, &more, (2.0, false), |t, f, room| {
        pen.big(t, f, room)
    });
    for (name, from, to) in [
        ("opens", &bar, card.clone()),
        ("closes", &card, bar.clone()),
        ("joins", &well, of("waiting", None)),
        ("word", &well, word.clone()),
        ("word-goes", &word, of("charging", None)),
    ] {
        let motion = strip::Motion { from: from.clone(), to };
        for ms in (0..=550).step_by(50) {
            let frame = motion.at(Duration::from_millis(ms)).0;
            save(&format!("{name}{ms:03}"), &frame, &strip::look::DARK, 2.0);
        }
    }
}

/// What the mouse does, on a desktop of its own that nobody sees, with a made-up mouse.
#[test]
#[ignore = "takes a while, in a window"]
fn the_mouse_on_it() {
    use window::seen::{bounds, click, is_there, lets_through, move_to};
    window::seen::on_a_desktop_of_its_own();
    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
    let show = |card: bool| {
        let strip = pretend::strip("waiting");
        window::show(window::Want {
            more: strip.as_ref().filter(|_| card).and_then(pretend::more),
            strip,
            ..window::Want::default()
        });
        wait(700);
    };
    show(true);
    let bar = bounds();
    let high = || bounds().bottom - bounds().top;
    let (middle, line, rest) = ((bar.left + bar.right) / 2, bar.top + 8, high());
    let comes = || {
        move_to(middle, line + 200);
        move_to(middle - 9, line);
        wait(150);
        move_to(middle, line);
    };
    let leaves = || {
        move_to(middle, line + 900);
        wait(1000);
        assert_eq!(
            (high(), lets_through()),
            (rest, false),
            "only the bar, and it takes the mouse again"
        );
    };
    let open = || high() > 5 * rest;

    comes();
    wait(250);
    assert!(!open() && lets_through(), "glass, and not still for long enough");
    move_to(middle + 40, line);
    wait(400);
    assert!(!open(), "it moved");
    wait(800);
    assert!(
        open() && lets_through(),
        "still: the card, whose first line lets clicks through"
    );
    move_to(middle, line + 60);
    wait(80);
    assert!(!lets_through(), "below that it doesn't");
    click();
    wait(100);
    assert!(open(), "nothing there to press");
    move_to(middle, bounds().bottom + 40);
    wait(200);
    assert!(open(), "gone for a moment");
    move_to(middle, line + 60);
    wait(500);
    assert!(open(), "and back");
    leaves();

    comes();
    wait(150);
    click();
    wait(1200);
    assert!(!open(), "a click before it opens is for what's under it");
    leaves();
    comes();
    wait(1200);
    assert!(open(), "it had left");
    click();
    wait(1500);
    assert!(
        !open() && lets_through(),
        "a click on its line closes it, and it stays shut"
    );
    leaves();

    comes();
    wait(1200);
    let at = bounds();
    let scale = rest as f32 / strip::look::HEIGHT;
    move_to(at.right - (40.0 * scale) as i32, at.bottom - (28.0 * scale) as i32);
    wait(80);
    click();
    wait(700);
    assert_eq!(high(), rest, "a button closes it");
    leaves();

    comes();
    wait(1200);
    assert!(open());
    window::folds();
    assert_eq!(
        (bounds(), window::width()),
        (bar, Some((bar.right - bar.left) as f32 / scale))
    );
    wait(900);
    assert!(!open(), "nor does it open again by itself");
    leaves();

    comes();
    wait(1200);
    assert!(open());
    show(false);
    assert_eq!(high(), rest, "others see the screen now");
    leaves();
    comes();
    wait(1200);
    assert!(!open() && lets_through());
    leaves();
    show(true);

    // The bar comes to where the mouse is: that's not the mouse coming to the bar.
    window::covered(true);
    wait(100);
    move_to(middle, line);
    window::covered(false);
    wait(400);
    move_to(middle, line);
    wait(1200);
    assert!(!open() && lets_through());
    move_to(middle + 20, line);
    wait(1200);
    assert!(open());

    // Switched off, with its card open: up over the edge as one piece, and down again when it's switched on.
    let whole = high();
    window::show(window::Want::default());
    let seen: Vec<_> = (0..12).map(|_| (wait(20), high(), is_there()).1).collect();
    println!("up from {whole}: {seen:?}");
    assert!(seen.is_sorted_by(|a, b| a >= b) && seen.iter().any(|h| (1..whole * 9 / 10).contains(h)));
    assert!(!is_there() && window::width().is_none());
    window::show(window::Want {
        strip: pretend::strip("waiting"),
        ..window::Want::default()
    });
    let seen: Vec<_> = (0..20).map(|_| (wait(20), high()).1).collect();
    println!("down to {rest}: {seen:?}");
    assert!(seen.is_sorted() && seen[0] < rest && is_there() && high() == rest);
    // Full screen, or something that hangs there: at once.
    window::covered(true);
    wait(30);
    assert!(!is_there());
}

/// What it costs, on a desktop of its own that nobody sees.
#[test]
#[ignore = "takes a minute and measures"]
fn what_it_costs() {
    use windows::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetGuiResources, GetProcessHandleCount, GR_GDIOBJECTS, GR_USEROBJECTS,
    };
    windows::core::link!("kernel32.dll" "system" fn QueryProcessCycleTime(process: windows::Win32::Foundation::HANDLE, cycles: *mut u64) -> i32);
    let cycles = || {
        let mut c = 0;
        // SAFETY: it only writes to `c`.
        unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut c) };
        c
    };
    let memory = || {
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of_val(&m) as u32;
        // SAFETY: it only writes to `m`, whose size it's told.
        unsafe {
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&raw mut m).cast::<PROCESS_MEMORY_COUNTERS>(),
                size,
            )
            .unwrap();
        }
        (m.PrivateUsage / 1024, m.WorkingSetSize / 1024)
    };
    let handles = || {
        let mut kernel = 0;
        // SAFETY: it only writes to `kernel`.
        unsafe {
            GetProcessHandleCount(GetCurrentProcess(), &mut kernel).unwrap();
            let gui = |kind| GetGuiResources(GetCurrentProcess(), kind);
            (kernel, gui(GR_GDIOBJECTS), gui(GR_USEROBJECTS))
        }
    };
    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
    let pass = |ms| {
        let before = (cycles(), window::seen::counts());
        wait(ms);
        let after = (cycles(), window::seen::counts());
        (after.0 - before.0, after.1 .0 - before.1 .0, after.1 .1 - before.1 .1)
    };
    let show = |name| {
        window::show(window::Want {
            strip: pretend::strip(name),
            ..window::Want::default()
        });
    };
    // How many cycles a second of work is here.
    let (start, from) = (std::time::Instant::now(), cycles());
    while start.elapsed() < Duration::from_millis(500) {
        std::hint::black_box(());
    }
    let second = (cycles() - from) as f64 * 2.0;
    let ms = |c: u64| c as f64 / second * 1000.0;

    window::seen::on_a_desktop_of_its_own();
    let empty = memory();
    println!("handles before (kernel, GDI, USER): {:?}", handles());
    show("well");
    let (c, _, pictures) = pass(1500);
    let there = memory();
    println!("first time: {:.1} ms of work, {pictures} pictures", ms(c));
    println!(
        "memory: {} KB more of its own, {} KB more in use",
        there.0 as i64 - empty.0 as i64,
        there.1 as i64 - empty.1 as i64
    );
    println!("handles at rest: {:?}", handles());
    let (c, wakes, pictures) = pass(60_000);
    println!(
        "60 s at rest: {:.3} ms of work, woke {wakes} times, {pictures} pictures",
        ms(c)
    );
    // Windows can still have told it something, like another window in front.
    assert_eq!(pictures, 0, "nothing at rest");
    let (mut work, mut drawn) = (0, 0);
    for k in 0..20 {
        show(if k % 2 == 0 { "waiting" } else { "well" });
        let (c, _, pictures) = pass(600);
        (work, drawn) = (work + c, drawn + pictures);
    }
    println!("a change: {:.2} ms of work, {} pictures", ms(work) / 20.0, drawn / 20);
    // With a word: it opens for it, waits, and closes again.
    show("charging");
    let (c, wakes, pictures) = pass(3_000);
    println!(
        "a word: {:.2} ms of work, {pictures} pictures, woke {wakes} times",
        ms(c)
    );
    show("low");
    let (c, wakes, pictures) = pass(300);
    println!(
        "a new number: {:.2} ms of work, {pictures} pictures, woke {wakes} times",
        ms(c)
    );
    let (c, wakes, pictures) = pass(5_000);
    println!("5 s after that: {:.3} ms of work, woke {wakes} times", ms(c));
    assert_eq!(pictures, 0, "nothing goes on after it moved");
    let (from, start) = (cycles(), std::time::Instant::now());
    for _ in 0..200 {
        window::covered(true);
        window::covered(false);
    }
    wait(300);
    println!(
        "away and back: {:.2} ms of work ({:?})",
        ms(cycles() - from) / 200.0,
        start.elapsed()
    );
    println!("handles at the end: {:?}", handles());
    let end = memory();
    println!(
        "memory at the end: {} KB more of its own",
        end.0 as i64 - empty.0 as i64
    );
    assert!(end.0 as i64 - (empty.0 as i64) < 10 * 1024);
}
